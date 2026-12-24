// SPDX-License-Identifier: GPL-3.0-or-later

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
    assert_eq!(items[0].kind, ma_veille_core::models::SourceKind::Brew);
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
    let legacy = write_jws(&serde_json::json!([{ "name": "a2ps", "desc": "stale" }]).to_string());
    std::fs::copy(legacy.path(), dir.path().join("formula.jws.json")).unwrap();

    let meta = load_brew_metadata(dir.path());
    assert!(meta.formulae["a2ps"].contains("Any-to-PostScript"));
    assert!(meta.casks.contains_key("0-ad"));
}

#[test]
fn load_brew_metadata_falls_back_to_legacy_cache() {
    // Homebrew 6 still writes formula.jws.json / cask.jws.json
    let dir = tempfile::tempdir().unwrap();
    let formula =
        write_jws(&serde_json::json!([{ "name": "ripgrep", "desc": "Search tool" }]).to_string());
    let cask = write_jws(&serde_json::json!([{ "token": "warp", "desc": "Terminal" }]).to_string());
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
    let formula =
        write_jws(&serde_json::json!([{ "name": "ripgrep", "desc": "Search tool" }]).to_string());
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

/// Checks this module's assumptions about Homebrew's private cache against this machine's
/// real one, which fixtures cannot. The release gate runs it by name.
#[test]
#[ignore = "reads this machine's Homebrew cache"]
fn real_homebrew_cache_matches_our_assumptions() {
    let cache = brew_cache_dir().unwrap();
    let meta = load_brew_metadata(&cache);
    for (subkind, described_by) in [("formula", &meta.formulae), ("cask", &meta.casks)] {
        let names = read_name_set(&cache.join(format!("{subkind}_names.txt")));
        assert!(
            names.len() > 2000,
            "{subkind}: only {} names, not a whole catalogue",
            names.len()
        );

        // One bare package name per line.
        let odd: Vec<&String> = names
            .iter()
            .filter(|n| {
                !n.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "@+._-".contains(c))
            })
            .take(5)
            .collect();
        assert!(odd.is_empty(), "{subkind}: not package names: {odd:?}");

        // The metadata is keyed by the same names.
        let described = names
            .iter()
            .filter(|n| described_by.contains_key(*n))
            .count();
        assert!(
            described * 10 >= names.len() * 9,
            "{subkind}: metadata for only {described} of {} names",
            names.len()
        );
    }
}
