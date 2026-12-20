// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use chrono::Utc;
use directories::BaseDirs;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use crate::db::Db;
use crate::models::{Item, SourceKind};

pub fn brew_cache_dir() -> PathBuf {
    BaseDirs::new()
        .expect("Could not determine system cache directory")
        .cache_dir()
        .join("Homebrew/api")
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

#[derive(Deserialize)]
struct RawCask {
    token: String,
    desc: Option<String>,
    homepage: Option<String>,
    version: Option<String>,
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
        if let Some(summary) = format_brew_summary(
            cask.desc.as_deref(),
            cask.version.as_deref(),
            None,
            cask.homepage.as_deref(),
            &[],
        ) {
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
                "[brew] Could not parse {}: {} — trying legacy cache files",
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
            if let Some(summary) = format_brew_summary(
                cask.desc.as_deref(),
                cask.version.as_deref(),
                None,
                cask.homepage.as_deref(),
                &[],
            ) {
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

fn read_name_set(path: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn diff_names(current: &Path, before: &Path) -> Vec<String> {
    let before_set = read_name_set(before);
    // A missing or empty before.txt is no baseline, not an empty Homebrew: Homebrew
    // itself reports nothing then and only seeds the file. Diffing against it would
    // report every package as new.
    if before_set.is_empty() {
        eprintln!(
            "[brew] No baseline in {} yet; not reporting new packages",
            before.display()
        );
        return Vec::new();
    }
    let current_set = read_name_set(current);
    let new: Vec<String> = current_set.difference(&before_set).cloned().collect();
    // More than this at once is not a brew update but a before.txt that does not
    // match names.txt (half copied, or from an older Homebrew format): report nothing.
    if new.len() > MAX_NEW_PER_UPDATE {
        eprintln!(
            "[brew] Warning: {} names in {} missing from {} — the two lists do not \
             match; not reporting new packages",
            new.len(),
            current.display(),
            before.display()
        );
        return Vec::new();
    }
    new
}

/// Most new names accepted from one diff, with a wide margin: the 79 `brew update` runs
/// that added packages from June to December 2026 added 78 at most, 14.5 on average.
const MAX_NEW_PER_UPDATE: usize = 1000;

fn make_brew_items(names: Vec<String>, subkind: &str, meta: &HashMap<String, String>) -> Vec<Item> {
    let now = Utc::now();
    names
        .into_iter()
        .map(|name| Item {
            id: 0,
            guid: format!("brew:{}:{}", subkind, name),
            source_name: "Homebrew".to_string(),
            title: format!("New {}: {}", subkind, name),
            url: Some(format!("https://formulae.brew.sh/{}/{}", subkind, name)),
            summary: meta.get(&name).cloned(),
            published_at: Some(now),
            fetched_at: now,
            read: false,
            kind: SourceKind::Brew,
        })
        .collect()
}

fn handle_update(cache_dir: &Path, db: &Db) -> Result<()> {
    let new_formulae = diff_names(
        &cache_dir.join("formula_names.txt"),
        &cache_dir.join("formula_names.before.txt"),
    );
    let new_casks = diff_names(
        &cache_dir.join("cask_names.txt"),
        &cache_dir.join("cask_names.before.txt"),
    );

    // Load metadata from JWS cache (one-time cost per brew update, ~800ms total)
    let meta = load_brew_metadata(cache_dir);

    // Insert new packages
    let all_items: Vec<Item> = make_brew_items(new_formulae, "formula", &meta.formulae)
        .into_iter()
        .chain(make_brew_items(new_casks, "cask", &meta.casks))
        .collect();

    let mut inserted = 0usize;
    for item in &all_items {
        match db.insert_item_if_new(item) {
            Ok(true) => inserted += 1,
            Ok(false) => {}
            // Logged and skipped, as the RSS poller does: one failure must not drop
            // the rest of this update nor its metadata refresh.
            Err(e) => eprintln!("[brew] DB error for {}: {}", item.guid, e),
        }
    }
    if inserted > 0 {
        eprintln!("[brew] {} new package(s) detected", inserted);
    }

    // Refresh metadata for all existing brew items — versions/descriptions
    // change on every brew update, not just for new packages.
    if let Err(e) = db.refresh_brew_metadata(&meta.formulae, &meta.casks) {
        eprintln!("[brew] Error refreshing metadata: {}", e);
    }

    Ok(())
}

pub fn run_brew_watcher(db: Db) -> Result<()> {
    let cache_dir = brew_cache_dir();
    let formula_path = cache_dir.join("formula_names.txt");
    let cask_path = cache_dir.join("cask_names.txt");

    if !cache_dir.exists() {
        eprintln!("[brew] Cache directory not found: {}", cache_dir.display());
        return Ok(());
    }

    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = RecommendedWatcher::new(tx, notify::Config::default())?;

    watcher.watch(&formula_path, RecursiveMode::NonRecursive)?;
    watcher.watch(&cask_path, RecursiveMode::NonRecursive)?;

    // Process the current diff immediately so existing new packages are visible on startup.
    if let Err(e) = handle_update(&cache_dir, &db) {
        eprintln!("[brew] Error on initial diff: {}", e);
    }

    eprintln!("[brew] Watching {} for updates", cache_dir.display());

    for event_result in rx {
        match event_result {
            Ok(event) => {
                if matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_)) {
                    // Debounce: both files update together; a short sleep lets both settle
                    std::thread::sleep(Duration::from_millis(200));
                    if let Err(e) = handle_update(&cache_dir, &db) {
                        eprintln!("[brew] Error processing update: {}", e);
                    }
                }
            }
            Err(e) => eprintln!("[brew] Watch error: {}", e),
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression: one failed insert returned from handle_update with `?`, so the other
    // new packages of that update and the metadata refresh were skipped, where the RSS
    // poller logs a failed insert and goes on.
    #[test]
    fn an_insert_error_does_not_abort_the_update() {
        let cache = tempfile::tempdir().unwrap();
        std::fs::write(cache.path().join("formula_names.before.txt"), "git\n").unwrap();
        std::fs::write(cache.path().join("formula_names.txt"), "git\nuv\n").unwrap();
        let db = Db::open_in_memory().unwrap();
        db.refuse_writes().unwrap();
        let result = handle_update(cache.path(), &db);
        assert!(result.is_ok(), "the update was aborted: {result:?}");
    }
    use std::io::Write;

    fn write_names(names: &[&str]) -> tempfile::NamedTempFile {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        for name in names {
            writeln!(f, "{}", name).unwrap();
        }
        f
    }

    #[test]
    fn diff_detects_new_names() {
        let before = write_names(&["cargo", "git"]);
        let current = write_names(&["cargo", "git", "uv"]);
        let mut new = diff_names(current.path(), before.path());
        new.sort();
        assert_eq!(new, vec!["uv"]);
    }

    #[test]
    fn diff_empty_when_no_change() {
        let before = write_names(&["cargo", "git"]);
        let current = write_names(&["cargo", "git"]);
        assert!(diff_names(current.path(), before.path()).is_empty());
    }

    // Regression: a missing before.txt was read as an empty list, so every package in
    // Homebrew was reported as new — 8,315 formulae, then 7,383 casks, around the
    // Homebrew 7.0.10 → 7.0.11 update.
    #[test]
    fn diff_reports_nothing_without_a_before_file() {
        let current = write_names(&["cargo", "git"]);
        let missing = std::path::PathBuf::from("/nonexistent/__before__.txt");
        let new = diff_names(current.path(), &missing);
        assert!(new.is_empty(), "no baseline, yet reported as new: {new:?}");
    }

    // Regression: an empty before.txt made every package look new, as a missing one did.
    #[test]
    fn diff_reports_nothing_when_before_file_is_empty() {
        let current = write_names(&["cargo", "git"]);
        let before = write_names(&[]);
        let new = diff_names(current.path(), before.path());
        assert!(
            new.is_empty(),
            "empty baseline, yet reported as new: {new:?}"
        );
    }

    // Regression: a before.txt that is non-empty but does not match names.txt — half
    // copied, or in an older format than a new Homebrew's names.txt — made every
    // unmatched name look new, the same flood as a missing one.
    #[test]
    fn diff_reports_nothing_when_implausibly_many_names_are_new() {
        let before = write_names(&["cargo", "git"]);
        let many: Vec<String> = (0..=1000).map(|i| format!("pkg-{i}")).collect();
        let current = write_names(&many.iter().map(String::as_str).collect::<Vec<_>>());
        let new = diff_names(current.path(), before.path());
        assert!(new.is_empty(), "{} names reported as new", new.len());
    }

    #[test]
    fn diff_reports_up_to_a_thousand_new_names() {
        let before = write_names(&["cargo"]);
        let many: Vec<String> = (0..1000).map(|i| format!("pkg-{i}")).collect();
        let current = write_names(&many.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(diff_names(current.path(), before.path()).len(), 1000);
    }

    #[test]
    fn diff_ignores_removed_names() {
        // Removed names should not appear — we only care about additions
        let before = write_names(&["cargo", "git", "old-tool"]);
        let current = write_names(&["cargo", "git"]);
        assert!(diff_names(current.path(), before.path()).is_empty());
    }

    #[test]
    fn make_brew_items_formula() {
        let meta = HashMap::new();
        let items = make_brew_items(vec!["uv".to_string(), "mise".to_string()], "formula", &meta);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].guid, "brew:formula:uv");
        assert_eq!(items[0].title, "New formula: uv");
        assert_eq!(items[0].source_name, "Homebrew");
        assert!(
            items[0]
                .url
                .as_deref()
                .unwrap()
                .contains("formulae.brew.sh/formula/uv")
        );
        assert_eq!(items[0].kind, crate::models::SourceKind::Brew);
    }

    #[test]
    fn make_brew_items_cask() {
        let meta = HashMap::new();
        let items = make_brew_items(vec!["warp".to_string()], "cask", &meta);
        assert_eq!(items[0].guid, "brew:cask:warp");
        assert_eq!(items[0].title, "New cask: warp");
        assert!(
            items[0]
                .url
                .as_deref()
                .unwrap()
                .contains("formulae.brew.sh/cask/warp")
        );
    }

    #[test]
    fn make_brew_items_uses_metadata() {
        let mut meta = HashMap::new();
        meta.insert(
            "uv".to_string(),
            "A fast Python package manager\n\nVersion: 0.5.0".to_string(),
        );
        let items = make_brew_items(vec!["uv".to_string(), "mise".to_string()], "formula", &meta);
        assert!(items[0].summary.is_some());
        assert!(items[0].summary.as_deref().unwrap().contains("fast Python"));
        assert!(items[1].summary.is_none()); // mise not in meta
    }

    #[test]
    fn format_brew_summary_formula() {
        let summary = format_brew_summary(
            Some("Fast package manager"),
            Some("1.2.3"),
            Some("MIT"),
            Some("https://example.com"),
            &["rust".to_string()],
        );
        let s = summary.unwrap();
        assert!(s.contains("Fast package manager"));
        assert!(s.contains("Version:  1.2.3"));
        assert!(s.contains("License:  MIT"));
        assert!(s.contains("Homepage: https://example.com"));
        assert!(s.contains("Deps:     rust"));
    }

    #[test]
    fn format_brew_summary_cask_no_license_no_deps() {
        let summary = format_brew_summary(
            Some("Screen sharing tool"),
            Some("2.0"),
            None,
            Some("https://example.com"),
            &[],
        );
        let s = summary.unwrap();
        assert!(s.contains("Screen sharing tool"));
        assert!(s.contains("Version:  2.0"));
        assert!(!s.contains("License"));
        assert!(!s.contains("Deps"));
    }

    #[test]
    fn format_brew_summary_all_none_returns_none() {
        assert!(format_brew_summary(None, None, None, None, &[]).is_none());
    }

    fn write_jws(payload_json: &str) -> tempfile::NamedTempFile {
        // Wrap the payload string inside a JWS envelope.
        // Homebrew uses unencoded JSON as the payload (RFC 7797), so the
        // payload value is a JSON string containing a JSON array.
        let jws = format!(
            r#"{{"payload": {}, "signatures": []}}"#,
            serde_json::to_string(payload_json).unwrap()
        );
        let mut f = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, jws.as_bytes()).unwrap();
        f
    }

    #[test]
    fn load_legacy_metadata_parses_formula_jws() {
        // Regression: payload was incorrectly assumed to be base64url;
        // Homebrew stores it as raw JSON in the JWS envelope.
        let payload = serde_json::json!([
            {
                "name": "ripgrep",
                "desc": "Search tool like grep and ag",
                "homepage": "https://github.com/BurntSushi/ripgrep",
                "license": "MIT OR Unlicense",
                "versions": { "stable": "14.1.1" },
                "dependencies": ["pcre2"]
            }
        ])
        .to_string();

        let f = write_jws(&payload);
        let meta = load_legacy_metadata(f.path(), false);

        assert!(meta.contains_key("ripgrep"), "formula name should be a key");
        let s = &meta["ripgrep"];
        assert!(s.contains("Search tool like grep"), "description");
        assert!(s.contains("14.1.1"), "version");
        assert!(s.contains("MIT OR Unlicense"), "license");
        assert!(
            s.contains("https://github.com/BurntSushi/ripgrep"),
            "homepage"
        );
        assert!(s.contains("pcre2"), "dependency");
    }

    #[test]
    fn load_legacy_metadata_parses_cask_jws() {
        let payload = serde_json::json!([
            {
                "token": "warp",
                "desc": "Rust-based terminal",
                "homepage": "https://www.warp.dev",
                "version": "0.2024.12.04.08.09.stable_04"
            }
        ])
        .to_string();

        let f = write_jws(&payload);
        let meta = load_legacy_metadata(f.path(), true);

        assert!(meta.contains_key("warp"), "cask token should be a key");
        let s = &meta["warp"];
        assert!(s.contains("Rust-based terminal"), "description");
        assert!(s.contains("0.2024.12"), "version");
        assert!(s.contains("https://www.warp.dev"), "homepage");
        assert!(!s.contains("License"), "casks have no license field");
        assert!(!s.contains("Deps"), "casks have no deps field");
    }

    fn internal_payload() -> String {
        // Shape of Homebrew ≥ 7 `internal/packages.<bottle_tag>.jws.json`
        serde_json::json!({
            "metadata": { "homebrew_version": "7.0.8", "bottle_tag": "arm64_tahoe" },
            "formulae": {
                "a2ps": {
                    "desc": "Any-to-PostScript filter",
                    "homepage": "https://www.gnu.org/software/a2ps/",
                    "license": { "GPL-3.0-or-later": { ":with": "GCC-exception-3.1" } },
                    "stable_version": "4.15.8",
                    "stable_dependencies": [
                        "bdw-gc",
                        { "pkgconf": ":build" },
                        { "bats": [":build", ":test"] },
                        { "libpaper": ":recommended" }
                    ]
                }
            },
            "casks": {
                "0-ad": {
                    "desc": "Real-time strategy game",
                    "homepage": "https://play0ad.com/",
                    "version": "0.28.0"
                }
            },
            "formula_aliases": {}
        })
        .to_string()
    }

    #[test]
    fn load_internal_metadata_parses_homebrew_7_payload() {
        // Regression: Homebrew 7 dropped formula.jws.json / cask.jws.json, so
        // every package lost its description in the UI.
        let f = write_jws(&internal_payload());
        let meta = load_internal_metadata(f.path()).unwrap();

        let s = &meta.formulae["a2ps"];
        assert!(s.contains("Any-to-PostScript filter"), "description");
        assert!(s.contains("Version:  4.15.8"), "version");
        assert!(
            s.contains("License:  GPL-3.0-or-later WITH GCC-exception-3.1"),
            "structured license"
        );
        assert!(s.contains("Homepage: https://www.gnu.org/software/a2ps/"));
        assert!(s.contains("bdw-gc"), "plain runtime dependency");
        assert!(s.contains("libpaper"), "tagged non-build dependency");
        assert!(!s.contains("pkgconf"), "build dependency excluded");
        assert!(!s.contains("bats"), "build/test dependency excluded");

        let c = &meta.casks["0-ad"];
        assert!(c.contains("Real-time strategy game"));
        assert!(c.contains("Version:  0.28.0"));
        assert!(!c.contains("License"));
    }

    #[test]
    fn format_license_renders_homebrew_dsl() {
        let render = |v: serde_json::Value| format_license(&v);
        assert_eq!(render(serde_json::json!("MIT")).as_deref(), Some("MIT"));
        assert_eq!(
            render(serde_json::json!({ ":any_of": ["MIT", "Apache-2.0"] })).as_deref(),
            Some("MIT OR Apache-2.0")
        );
        assert_eq!(
            render(serde_json::json!({ ":all_of": ["BSD-3-Clause", ":public_domain"] })).as_deref(),
            Some("BSD-3-Clause AND Public Domain")
        );
        assert_eq!(
            render(serde_json::json!({ ":all_of": [
                "Apache-2.0",
                { "Apache-2.0": { ":with": "LLVM-exception" } },
                { ":any_of": ["MIT", "NCSA"] }
            ] }))
            .as_deref(),
            Some("Apache-2.0 AND Apache-2.0 WITH LLVM-exception AND (MIT OR NCSA)")
        );
        assert_eq!(render(serde_json::json!(":cannot_represent")), None);
    }

    #[test]
    fn load_brew_metadata_prefers_internal_cache() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("internal")).unwrap();
        let internal = write_jws(&internal_payload());
        std::fs::copy(
            internal.path(),
            dir.path().join("internal/packages.arm64_tahoe.jws.json"),
        )
        .unwrap();
        // A stale legacy file must be ignored when the internal one exists
        let legacy =
            write_jws(&serde_json::json!([{ "name": "a2ps", "desc": "stale" }]).to_string());
        std::fs::copy(legacy.path(), dir.path().join("formula.jws.json")).unwrap();

        let meta = load_brew_metadata(dir.path());
        assert!(meta.formulae["a2ps"].contains("Any-to-PostScript"));
        assert!(meta.casks.contains_key("0-ad"));
    }

    #[test]
    fn load_brew_metadata_falls_back_to_legacy_cache() {
        // Homebrew 6 still writes formula.jws.json / cask.jws.json
        let dir = tempfile::tempdir().unwrap();
        let formula = write_jws(
            &serde_json::json!([{ "name": "ripgrep", "desc": "Search tool" }]).to_string(),
        );
        let cask =
            write_jws(&serde_json::json!([{ "token": "warp", "desc": "Terminal" }]).to_string());
        std::fs::copy(formula.path(), dir.path().join("formula.jws.json")).unwrap();
        std::fs::copy(cask.path(), dir.path().join("cask.jws.json")).unwrap();

        let meta = load_brew_metadata(dir.path());
        assert!(meta.formulae["ripgrep"].contains("Search tool"));
        assert!(meta.casks["warp"].contains("Terminal"));
    }

    #[test]
    fn load_brew_metadata_falls_back_when_internal_is_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("internal")).unwrap();
        std::fs::write(
            dir.path().join("internal/packages.x86_64_linux.jws.json"),
            "garbage",
        )
        .unwrap();
        let formula = write_jws(
            &serde_json::json!([{ "name": "ripgrep", "desc": "Search tool" }]).to_string(),
        );
        std::fs::copy(formula.path(), dir.path().join("formula.jws.json")).unwrap();

        let meta = load_brew_metadata(dir.path());
        assert!(meta.formulae["ripgrep"].contains("Search tool"));
    }

    #[test]
    fn load_brew_metadata_empty_when_no_cache() {
        let dir = tempfile::tempdir().unwrap();
        let meta = load_brew_metadata(dir.path());
        assert!(meta.formulae.is_empty() && meta.casks.is_empty());
    }

    #[test]
    fn load_legacy_metadata_returns_empty_on_missing_file() {
        let missing = std::path::PathBuf::from("/nonexistent/formula.jws.json");
        assert!(load_legacy_metadata(&missing, false).is_empty());
    }

    #[test]
    fn load_legacy_metadata_returns_empty_on_malformed_jws() {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, b"not valid json at all").unwrap();
        assert!(load_legacy_metadata(f.path(), false).is_empty());
    }
}
