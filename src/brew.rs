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

/// Load formula or cask metadata from the local Homebrew JWS cache.
/// Returns a map of `name → formatted summary string`.
/// Returns an empty map on any error (file missing, parse failure, etc.)
pub fn load_brew_metadata(jws_path: &Path, is_cask: bool) -> HashMap<String, String> {
    let content = match std::fs::read_to_string(jws_path) {
        Ok(c) => c,
        Err(_) => return HashMap::new(),
    };
    let envelope: JwsEnvelope = match serde_json::from_str(&content) {
        Ok(e) => e,
        Err(_) => return HashMap::new(),
    };

    // Homebrew stores the payload as raw JSON (RFC 7797 unencoded payload),
    // not as base64url — parse it directly.
    let mut map = HashMap::new();

    if is_cask {
        let casks: Vec<RawCask> = match serde_json::from_str(&envelope.payload) {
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
        let formulas: Vec<RawFormula> = match serde_json::from_str(&envelope.payload) {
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
    let current_set = read_name_set(current);
    let before_set = read_name_set(before);
    current_set.difference(&before_set).cloned().collect()
}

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
    let formula_meta = load_brew_metadata(&cache_dir.join("formula.jws.json"), false);
    let cask_meta = load_brew_metadata(&cache_dir.join("cask.jws.json"), true);

    // Insert new packages
    let all_items: Vec<Item> = make_brew_items(new_formulae, "formula", &formula_meta)
        .into_iter()
        .chain(make_brew_items(new_casks, "cask", &cask_meta))
        .collect();

    let mut inserted = 0usize;
    for item in &all_items {
        if db.insert_item_if_new(item)? {
            inserted += 1;
        }
    }
    if inserted > 0 {
        eprintln!("[brew] {} new package(s) detected", inserted);
    }

    // Refresh metadata for all existing brew items — versions/descriptions
    // change on every brew update, not just for new packages.
    if let Err(e) = db.refresh_brew_metadata(&formula_meta, &cask_meta) {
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

    #[test]
    fn diff_treats_missing_before_as_empty() {
        // before.txt may not exist on first run — all current names are "new"
        let current = write_names(&["cargo"]);
        let missing = std::path::PathBuf::from("/nonexistent/__before__.txt");
        let new = diff_names(current.path(), &missing);
        assert_eq!(new, vec!["cargo"]);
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
    fn load_brew_metadata_parses_formula_jws() {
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
        let meta = load_brew_metadata(f.path(), false);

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
    fn load_brew_metadata_parses_cask_jws() {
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
        let meta = load_brew_metadata(f.path(), true);

        assert!(meta.contains_key("warp"), "cask token should be a key");
        let s = &meta["warp"];
        assert!(s.contains("Rust-based terminal"), "description");
        assert!(s.contains("0.2024.12"), "version");
        assert!(s.contains("https://www.warp.dev"), "homepage");
        assert!(!s.contains("License"), "casks have no license field");
        assert!(!s.contains("Deps"), "casks have no deps field");
    }

    #[test]
    fn load_brew_metadata_returns_empty_on_missing_file() {
        let missing = std::path::PathBuf::from("/nonexistent/formula.jws.json");
        assert!(load_brew_metadata(&missing, false).is_empty());
    }

    #[test]
    fn load_brew_metadata_returns_empty_on_malformed_jws() {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, b"not valid json at all").unwrap();
        assert!(load_brew_metadata(f.path(), false).is_empty());
    }
}
