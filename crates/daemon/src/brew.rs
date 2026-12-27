// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use chrono::Utc;
use directories::BaseDirs;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use crate::config_watch::changes_one_of;
use ma_veille_core::db::Db;
use ma_veille_core::models::{BREW_SOURCE, NewItem, SourceKind, brew_guid};

/// Homebrew's API cache, or `None` when the system gives this user no home directory.
pub fn brew_cache_dir() -> Option<PathBuf> {
    // As Homebrew reads it: empty means unset.
    let moved = std::env::var_os("HOMEBREW_CACHE").filter(|dir| !dir.is_empty());
    let cache = match moved {
        Some(dir) => PathBuf::from(dir),
        None => BaseDirs::new()?.cache_dir().join("Homebrew"),
    };
    Some(cache.join("api"))
}

// ── JWS metadata parsing ──────────────────────────────────────────────────────

#[derive(Deserialize)]
struct JwsEnvelope {
    payload: String,
}

// Raw serde structs — private, only used for deserialisation
#[derive(Deserialize)]
struct RawFormula {
    name: String,
    desc: Option<String>,
    homepage: Option<String>,
    license: Option<String>,
    versions: Option<RawFormulaVersions>,
    dependencies: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct RawFormulaVersions {
    stable: Option<String>,
}

/// Homebrew 7 keeps these fields and keys casks by token instead.
#[derive(Deserialize)]
struct RawCask {
    token: String,
    #[serde(flatten)]
    fields: RawInternalCask,
}

// Homebrew ≥ 7 internal API: a single payload holding both formulae and casks,
// keyed by name. Casks keep the legacy field names, minus `token`.
#[derive(Deserialize)]
struct RawPackages {
    #[serde(default)]
    formulae: HashMap<String, RawInternalFormula>,
    #[serde(default)]
    casks: HashMap<String, RawInternalCask>,
}

#[derive(Deserialize)]
struct RawInternalFormula {
    desc: Option<String>,
    homepage: Option<String>,
    /// A plain SPDX id, or Homebrew's license DSL (see `format_license`).
    license: Option<serde_json::Value>,
    stable_version: Option<String>,
    #[serde(default)]
    stable_dependencies: Vec<RawDependency>,
}

#[derive(Deserialize)]
struct RawInternalCask {
    desc: Option<String>,
    homepage: Option<String>,
    version: Option<String>,
}

impl RawInternalCask {
    fn summary(&self) -> Option<String> {
        format_brew_summary(
            self.desc.as_deref(),
            self.version.as_deref(),
            None,
            self.homepage.as_deref(),
            &[],
        )
    }
}

/// Either `"pcre2"` or `{"pkgconf": ":build"}` / `{"foo": [":build", ":test"]}`.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawDependency {
    Name(String),
    Tagged(HashMap<String, serde_json::Value>),
}

/// Render Homebrew's license DSL as an SPDX expression, as the legacy API did:
/// `{":any_of": [..]}` → `A OR B`, `{":all_of": [..]}` → `A AND B`,
/// `{"GPL-3.0-or-later": {":with": "GCC-exception-3.1"}}` → `… WITH …`.
/// Nested compound expressions are parenthesised.
fn format_license(license: &serde_json::Value) -> Option<String> {
    use serde_json::Value;

    fn render(value: &Value, nested: bool) -> Option<String> {
        match value {
            Value::String(s) if s == ":public_domain" => Some("Public Domain".to_string()),
            Value::String(s) if s == ":cannot_represent" => None,
            Value::String(s) => Some(s.clone()),
            Value::Object(map) => {
                let parts: Vec<String> = map
                    .iter()
                    .filter_map(|(key, inner)| match (key.as_str(), inner) {
                        (":any_of" | ":all_of", Value::Array(items)) => {
                            let op = if key == ":any_of" { " OR " } else { " AND " };
                            let rendered: Vec<String> =
                                items.iter().filter_map(|i| render(i, true)).collect();
                            match rendered.len() {
                                0 => None,
                                1 => rendered.into_iter().next(),
                                _ if nested => Some(format!("({})", rendered.join(op))),
                                _ => Some(rendered.join(op)),
                            }
                        }
                        (id, Value::Object(opts)) => match opts.get(":with") {
                            Some(Value::String(exception)) => {
                                Some(format!("{} WITH {}", id, exception))
                            }
                            _ => Some(id.to_string()),
                        },
                        _ => None,
                    })
                    .collect();
                (!parts.is_empty()).then(|| parts.join(" AND "))
            }
            _ => None,
        }
    }

    render(license, false)
}

/// Runtime dependencies only, matching the legacy `dependencies` field.
fn runtime_dependencies(deps: Vec<RawDependency>) -> Vec<String> {
    let is_build_or_test = |tag: &serde_json::Value| match tag {
        serde_json::Value::String(s) => s == ":build" || s == ":test",
        serde_json::Value::Array(tags) => tags
            .iter()
            .any(|t| t.as_str().is_some_and(|s| s == ":build" || s == ":test")),
        _ => false,
    };
    deps.into_iter()
        .flat_map(|dep| match dep {
            RawDependency::Name(name) => vec![name],
            RawDependency::Tagged(map) => map
                .into_iter()
                .filter(|(_, tag)| !is_build_or_test(tag))
                .map(|(name, _)| name)
                .collect(),
        })
        .collect()
}

/// Formula and cask summaries, keyed by name.
#[derive(Default)]
pub struct BrewMetadata {
    pub formulae: HashMap<String, String>,
    pub casks: HashMap<String, String>,
}

fn format_brew_summary(
    desc: Option<&str>,
    version: Option<&str>,
    license: Option<&str>,
    homepage: Option<&str>,
    deps: &[String],
) -> Option<String> {
    if desc.is_none() && version.is_none() && homepage.is_none() {
        return None;
    }
    let mut lines: Vec<String> = Vec::new();
    if let Some(d) = desc {
        lines.push(d.to_string());
        lines.push(String::new()); // blank separator
    }
    if let Some(v) = version {
        lines.push(format!("Version:  {}", v));
    }
    if let Some(l) = license {
        lines.push(format!("License:  {}", l));
    }
    if let Some(h) = homepage {
        lines.push(format!("Homepage: {}", h));
    }
    if !deps.is_empty() {
        lines.push(format!("Deps:     {}", deps.join(", ")));
    }
    Some(lines.join("\n"))
}

/// Read a JWS file and return its payload. Homebrew stores the payload as raw
/// JSON (RFC 7797 unencoded payload), not as base64url.
fn read_jws_payload(jws_path: &Path) -> Result<String> {
    let content = std::fs::read_to_string(jws_path)?;
    let envelope: JwsEnvelope = serde_json::from_str(&content)?;
    Ok(envelope.payload)
}

/// The most recently written `internal/packages.<bottle_tag>.jws.json`, if any.
/// The bottle tag depends on the architecture and macOS version (e.g. `arm64_tahoe`).
fn find_internal_packages_jws(cache_dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(cache_dir.join("internal"))
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("packages.") && name.ends_with(".jws.json")
        })
        .max_by_key(|entry| entry.metadata().and_then(|m| m.modified()).ok())
        .map(|entry| entry.path())
}

/// Load metadata from the Homebrew ≥ 7 internal API cache
/// (`internal/packages.<bottle_tag>.jws.json`).
pub fn load_internal_metadata(jws_path: &Path) -> Result<BrewMetadata> {
    let packages: RawPackages = serde_json::from_str(&read_jws_payload(jws_path)?)?;
    let mut meta = BrewMetadata::default();

    for (name, f) in packages.formulae {
        let deps = runtime_dependencies(f.stable_dependencies);
        let license = f.license.as_ref().and_then(format_license);
        if let Some(summary) = format_brew_summary(
            f.desc.as_deref(),
            f.stable_version.as_deref(),
            license.as_deref(),
            f.homepage.as_deref(),
            &deps,
        ) {
            meta.formulae.insert(name, summary);
        }
    }
    for (token, cask) in packages.casks {
        if let Some(summary) = cask.summary() {
            meta.casks.insert(token, summary);
        }
    }

    Ok(meta)
}

/// Load package metadata from the local Homebrew cache.
///
/// Prefers the Homebrew ≥ 7 internal API file, and falls back to the legacy
/// `formula.jws.json` / `cask.jws.json` pair still written by Homebrew 6.
/// Returns empty maps (and logs why) when neither can be read.
pub fn load_brew_metadata(cache_dir: &Path) -> BrewMetadata {
    if let Some(path) = find_internal_packages_jws(cache_dir) {
        match load_internal_metadata(&path) {
            Ok(meta) => return meta,
            Err(e) => eprintln!(
                "[brew] Could not parse {}: {:#} — trying legacy cache files",
                path.display(),
                e
            ),
        }
    }

    let meta = BrewMetadata {
        formulae: load_legacy_metadata(&cache_dir.join("formula.jws.json"), false),
        casks: load_legacy_metadata(&cache_dir.join("cask.jws.json"), true),
    };
    if meta.formulae.is_empty() && meta.casks.is_empty() {
        eprintln!(
            "[brew] No package metadata found in {} — descriptions will be missing",
            cache_dir.display()
        );
    }
    meta
}

/// Load formula or cask metadata from a legacy (Homebrew ≤ 6) JWS cache file.
/// Returns a map of `name → formatted summary string`.
/// Returns an empty map on any error (file missing, parse failure, etc.)
pub fn load_legacy_metadata(jws_path: &Path, is_cask: bool) -> HashMap<String, String> {
    let Ok(payload) = read_jws_payload(jws_path) else {
        return HashMap::new();
    };
    let mut map = HashMap::new();

    if is_cask {
        let casks: Vec<RawCask> = match serde_json::from_str(&payload) {
            Ok(c) => c,
            Err(_) => return map,
        };
        for cask in casks {
            if let Some(summary) = cask.fields.summary() {
                map.insert(cask.token, summary);
            }
        }
    } else {
        let formulas: Vec<RawFormula> = match serde_json::from_str(&payload) {
            Ok(f) => f,
            Err(_) => return map,
        };
        for f in formulas {
            let version = f.versions.and_then(|v| v.stable);
            let deps = f.dependencies.unwrap_or_default();
            if let Some(summary) = format_brew_summary(
                f.desc.as_deref(),
                version.as_deref(),
                f.license.as_deref(),
                f.homepage.as_deref(),
                &deps,
            ) {
                map.insert(f.name, summary);
            }
        }
    }

    map
}

// ── Item construction ─────────────────────────────────────────────────────────

/// Most unknown names accepted at once, with a wide margin: the 79 `brew update` runs
/// that added packages from June to December 2026 added 78 at most, 14.5 on average.
/// More than this at once means Homebrew's list changed shape — or, at that pace,
/// that the daemon was stopped for months — not that a thousand packages landed.
///
/// A count, not the share of known names still listed: Homebrew rewrites names.txt in
/// place, so a read can catch it half-written, and a partial list must not replace
/// the baseline.
const MAX_NEW_PER_UPDATE: usize = 1000;

/// The names listed in a Homebrew names file, or `None` when it is missing, unreadable
/// or empty: Homebrew is rewriting it, or no longer writes it. Logged either way, so a
/// change in Homebrew's cache shows up instead of silently stopping detection.
fn read_names(path: &Path) -> Option<BTreeSet<String>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("[brew] Cannot read {}: {e:#}", path.display());
            return None;
        }
    };
    let names: BTreeSet<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    if names.is_empty() {
        eprintln!("[brew] {} lists no package", path.display());
        return None;
    }
    Some(names)
}

/// How long a names file must stay unchanged before its list is taken.
const SETTLE: Duration = Duration::from_millis(200);

/// [`read_names`], taken only if a second read `settle` later gives the same list.
///
/// Homebrew rewrites names.txt in place (`Pathname#write`), so one read can catch it
/// half written: a cut-off list would become the baseline, a cut-off last name would
/// be reported as a package. When the two reads differ the file is still being
/// written, and the write's own event, already queued, brings the complete list.
fn read_settled_names(path: &Path, settle: Duration) -> Option<BTreeSet<String>> {
    let first = read_names(path)?;
    std::thread::sleep(settle);
    let second = read_names(path)?;
    if first != second {
        eprintln!(
            "[brew] {} changed while being read; waiting for its next change",
            path.display()
        );
        return None;
    }
    Some(second)
}

/// What Homebrew's current list means against the names already seen.
#[derive(Debug, PartialEq)]
enum NamesChange {
    /// No name seen yet: the list becomes the baseline, nothing is new.
    FirstSight,
    /// Names never seen before, to report.
    New(Vec<String>),
    /// This many unknown names at once cannot be real additions: they join the baseline,
    /// nothing is reported.
    Reshaped(usize),
}

fn classify(known: &BTreeSet<String>, current: &BTreeSet<String>) -> NamesChange {
    if known.is_empty() {
        return NamesChange::FirstSight;
    }
    let new: Vec<String> = current.difference(known).cloned().collect();
    if new.len() > MAX_NEW_PER_UPDATE {
        NamesChange::Reshaped(new.len())
    } else {
        NamesChange::New(new)
    }
}

/// The `subkind` packages to report as new, none when the database fails. A baseline is
/// recorded here; the new names themselves are recorded once their items are stored.
///
/// New means never seen by ma-veille, not absent from Homebrew's `*_names.before.txt`:
/// Homebrew rotates that file for its own report and leaves it missing at times.
fn new_names(cache_dir: &Path, db: &Db, subkind: &str) -> Vec<String> {
    find_new_names(cache_dir, db, subkind).unwrap_or_else(|e| {
        eprintln!("[brew] DB error for the {subkind} names: {e:#}");
        Vec::new()
    })
}

fn find_new_names(cache_dir: &Path, db: &Db, subkind: &str) -> Result<Vec<String>> {
    let path = cache_dir.join(format!("{subkind}_names.txt"));
    let Some(current) = read_settled_names(&path, SETTLE) else {
        return Ok(Vec::new());
    };
    match classify(&db.daemon().brew_known_names(subkind)?, &current) {
        NamesChange::FirstSight => {
            eprintln!(
                "[brew] Recorded {} {subkind} names as the baseline",
                current.len()
            );
            db.daemon().add_brew_known_names(subkind, &current)?;
            Ok(Vec::new())
        }
        NamesChange::Reshaped(count) => {
            eprintln!(
                "[brew] Warning: {count} unknown {subkind} names at once — Homebrew's list \
                 changed shape, or the daemon was stopped for months. Recorded them, \
                 reported none."
            );
            db.daemon().add_brew_known_names(subkind, &current)?;
            Ok(Vec::new())
        }
        NamesChange::New(new) => Ok(new),
    }
}

fn make_brew_items(
    names: &[String],
    subkind: &str,
    meta: &HashMap<String, String>,
) -> Vec<NewItem> {
    let now = Utc::now();
    names
        .iter()
        .map(|name| NewItem {
            guid: brew_guid(subkind, name),
            known_by_link: false,
            source_name: BREW_SOURCE.to_string(),
            title: Some(format!("New {}: {}", subkind, name)),
            url: Some(format!("https://formulae.brew.sh/{}/{}", subkind, name)),
            summary: meta.get(name).cloned(),
            published_at: Some(now),
            fetched_at: now,
            kind: SourceKind::Brew,
        })
        .collect()
}

/// Stores the `subkind` packages `names` as items, and returns how many were.
fn store_packages(
    db: &Db,
    subkind: &str,
    names: &[String],
    meta: &HashMap<String, String>,
) -> usize {
    let stored = db
        .daemon()
        .insert_items(&make_brew_items(names, subkind, meta), "brew");
    if let Err(e) = db.daemon().add_stored_brew_names(subkind, names) {
        eprintln!("[brew] DB error for the {subkind} names: {e:#}");
    }
    stored
}

/// Stores the new packages and refreshes the descriptions of the others. A step that fails
/// is logged, and the next ones still run.
fn handle_update(cache_dir: &Path, db: &Db) {
    let new_formulae = new_names(cache_dir, db, "formula");
    let new_casks = new_names(cache_dir, db, "cask");

    // Read once per brew update: Homebrew's cache weighs several megabytes.
    let meta = load_brew_metadata(cache_dir);

    let formulae = store_packages(db, "formula", &new_formulae, &meta.formulae);
    let casks = store_packages(db, "cask", &new_casks, &meta.casks);
    eprintln!("[brew] Update: {formulae} new formulae, {casks} new casks");

    // Refresh metadata for all existing brew items — versions/descriptions
    // change on every brew update, not just for new packages.
    if let Err(e) = db
        .daemon()
        .refresh_brew_metadata(&meta.formulae, &meta.casks)
    {
        eprintln!("[brew] Error refreshing metadata: {:#}", e);
    }
}

pub fn run_brew_watcher(db: Db) -> Result<()> {
    let Some(cache_dir) = brew_cache_dir() else {
        eprintln!("[brew] No cache directory for this user: Homebrew is not watched");
        return Ok(());
    };
    let lists = [
        cache_dir.join("formula_names.txt"),
        cache_dir.join("cask_names.txt"),
    ];

    if !cache_dir.exists() {
        eprintln!("[brew] Cache directory not found: {}", cache_dir.display());
        return Ok(());
    }

    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = RecommendedWatcher::new(tx, notify::Config::default())?;

    // The directory rather than the lists: Homebrew moves each away before it writes the new
    // one, and on Linux a watch follows the old file, not its name.
    watcher.watch(&cache_dir, RecursiveMode::NonRecursive)?;

    // Process the current diff immediately so existing new packages are visible on startup.
    handle_update(&cache_dir, &db);

    eprintln!("[brew] Watching {} for updates", cache_dir.display());

    for event in &rx {
        match event {
            Ok(event) if changes_one_of(&event, &lists) => {
                // One `brew update` is many events: wait for the last one.
                while rx.recv_timeout(SETTLE).is_ok() {}
                handle_update(&cache_dir, &db);
            }
            Ok(_) => {}
            Err(e) => eprintln!("[brew] Watch error: {}", e),
        }
    }

    Ok(())
}

#[cfg(test)]
#[path = "brew_tests.rs"]
mod tests;
