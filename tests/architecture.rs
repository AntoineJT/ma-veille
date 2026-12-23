// SPDX-License-Identifier: GPL-3.0-or-later

//! The boundaries the compiler does not see inside one crate, read from the sources.
//!
//! - `src/shared/` is what both programs use: it imports neither `daemon` nor `tui`.
//! - `src/daemon/` and `src/tui/` never import each other, and each binary imports
//!   only its own side: the TUI never runs the daemon's sources, the daemon never
//!   draws.
//! - Each third-party crate stays where its job is (`CRATES`): SQL in the database
//!   module, the network in the RSS poller, the terminal in the TUI. A new
//!   dependency fails here until it is given a place.
//! - The TUI reads the clock only through `App::now`, which the screenshots fix, and
//!   never prints to stderr, which is its screen.
//!
//! The probes at the bottom prove that each rule catches what it is meant to.

use std::path::{Path, PathBuf};

/// Where each dependency may be used, as path prefixes from the repository root.
/// `ANYWHERE` is for the crates every part needs (errors, dates).
const CRATES: &[(&str, &[&str], &str)] = &[
    ("anyhow", ANYWHERE, ""),
    ("chrono", ANYWHERE, ""),
    (
        "rusqlite",
        &["src/shared/db.rs"],
        "SQL stays in the database module: the rest asks Db",
    ),
    (
        "reqwest",
        &["src/daemon/rss.rs"],
        "only the RSS poller goes on the network; the TUI never does",
    ),
    (
        "feed_rs",
        &["src/daemon/rss.rs"],
        "feeds are parsed by the RSS poller",
    ),
    (
        "notify",
        &["src/daemon/", "src/bin/daemon.rs"],
        "watching files is the daemon's job",
    ),
    (
        "tokio",
        &["src/daemon/", "src/bin/", "src/tui/events.rs"],
        "the runtime belongs to the binaries, the daemon's tasks and the TUI's events",
    ),
    (
        "ratatui",
        &["src/tui/", "src/bin/tui.rs", "examples/"],
        "drawing belongs to the TUI",
    ),
    (
        "crossterm",
        &["src/tui/events.rs", "src/bin/tui.rs"],
        "the terminal is read by the TUI's events and set up by its binary",
    ),
    (
        "html2text",
        &["src/tui/ui.rs"],
        "summaries are turned into text where they are drawn",
    ),
    (
        "open",
        &["src/bin/tui.rs"],
        "only the TUI binary opens a link, on a key press",
    ),
    (
        "directories",
        &["src/shared/", "src/daemon/brew.rs"],
        "app paths are decided in shared/, the Homebrew cache in the brew watcher",
    ),
    (
        "serde",
        &["src/shared/", "src/daemon/"],
        "the config and Homebrew's cache are parsed there",
    ),
    (
        "serde_json",
        &["src/daemon/brew.rs"],
        "only Homebrew's cache is JSON",
    ),
    (
        "toml",
        &["src/shared/config.rs", "src/bin/tui.rs"],
        "config.toml is read in shared/ and edited by the TUI's add-feed form",
    ),
];

const ANYWHERE: &[&str] = &[""];

/// Module paths a file may not name, by where the file is.
fn forbidden_modules(file: &str) -> &'static [(&'static str, &'static str)] {
    const SHARED: &str = "src/shared/ is what both programs use: it imports neither daemon nor tui";
    const DAEMON: &str = "the daemon and the TUI never import each other";
    const BIN_DAEMON: &str = "the daemon binary runs the daemon's sources, never the TUI";
    const BIN_TUI: &str = "the TUI binary never runs the daemon's sources";
    if file.starts_with("src/shared") {
        &[("crate::daemon", SHARED), ("crate::tui", SHARED)]
    } else if file.starts_with("src/daemon") {
        &[("crate::tui", DAEMON)]
    } else if file.starts_with("src/tui") {
        &[("crate::daemon", DAEMON)]
    } else if file == "src/bin/daemon.rs" {
        &[("ma_veille::tui", BIN_DAEMON)]
    } else if file == "src/bin/tui.rs" {
        &[("ma_veille::daemon", BIN_TUI)]
    } else {
        &[]
    }
}

/// The module whose unit tests `file` holds: `src/tui/app.rs` for `src/tui/app_tests.rs`.
fn tested_module(file: &str) -> Option<String> {
    let module = file.strip_suffix("_tests.rs")?;
    Some(format!("{module}.rs"))
}

/// Everything that breaks a rule in `file` (a path from the repository root). A
/// module's unit tests keep to its imports and crates, not to the rules of what runs.
fn violations(file: &str, source: &str, dependencies: &[String]) -> Vec<String> {
    let tested = tested_module(file);
    let module = tested.as_deref().unwrap_or(file);
    let code = strip_comments(source);
    let mut found = Vec::new();

    for (import, why) in forbidden_modules(module) {
        if contains_path(&code, import) {
            found.push(format!("{file}: names {import}: {why}"));
        }
    }
    // A grouped import would hide the module behind a brace from the rule above.
    for root in ["crate::{", "ma_veille::{"] {
        if code.contains(root) {
            found.push(format!(
                "{file}: `use {root}…}}` hides which part it imports: write one use per part"
            ));
        }
    }
    if code.contains("super::super") {
        found.push(format!(
            "{file}: super::super climbs out of its part: name the module from crate::"
        ));
    }

    for dependency in dependencies {
        let Some((_, allowed, why)) = CRATES.iter().find(|(name, ..)| name == dependency) else {
            continue;
        };
        let used = contains_path(&code, &format!("{dependency}::"))
            || code.contains(&format!("use {dependency};"));
        if used && !allowed.iter().any(|prefix| module.starts_with(prefix)) {
            found.push(format!("{file}: uses {dependency}: {why}"));
        }
    }

    // A *_tests.rs escapes the rules below and the coverage: only tests may be in one.
    let shipped = without_test_items(&code);
    if ["mod tests;", "_tests;", "_tests.rs\""]
        .iter()
        .any(|declaration| shipped.contains(declaration))
    {
        found.push(format!(
            "{file}: a tests module without #[cfg(test)]: its file would ship unchecked"
        ));
    }

    let in_tui = file.starts_with("src/tui") || file == "src/bin/tui.rs";
    if in_tui && tested.is_none() {
        let production = without_test_items(&code);
        if file != "src/tui/app.rs" {
            for clock in ["Utc::now", "Local::now"] {
                if production.contains(clock) {
                    found.push(format!(
                        "{file}: calls {clock}: the TUI reads the time through App::now, \
                         which the screenshots fix"
                    ));
                }
            }
        }
        // print! and println! are clippy's (print_stdout, in Cargo.toml).
        for print in ["eprint!", "eprintln!"] {
            if contains_path(&production, print) {
                found.push(format!(
                    "{file}: calls {print}: the TUI's stderr is its screen, which a print \
                     breaks; say it in the status bar"
                ));
            }
        }
    }
    found
}

/// `code` without the items under `#[cfg(test)]`. An item ends at its `;`, at the end of
/// its `{…}` block, or — a field, a variant — at the `,` or the `}` that closes its
/// parent, which stays. String and char literals are skipped, so a brace in one does
/// not count, and `'a` is told apart from `'{'`.
fn without_test_items(code: &str) -> String {
    const ATTRIBUTE: &str = "#[cfg(test)]";
    let mut out = String::new();
    let mut rest = code;
    while let Some(at) = rest.find(ATTRIBUTE) {
        out.push_str(&rest[..at]);
        rest = &rest[at + ATTRIBUTE.len()..];
        rest = &rest[item_end(rest)..];
    }
    out.push_str(rest);
    out
}

/// Where the item at the start of `code` ends, as a byte offset.
fn item_end(code: &str) -> usize {
    let bytes = code.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                // r#"…"#: the literal ends at a quote followed by as many #.
                let hashes = bytes[..i].iter().rev().take_while(|&&b| b == b'#').count();
                let raw = i > hashes && bytes[i - hashes - 1] == b'r';
                if raw {
                    let close = format!("\"{}", "#".repeat(hashes));
                    i = code[i + 1..]
                        .find(&close)
                        .map_or(bytes.len(), |n| i + n + close.len());
                } else {
                    i = literal_end(bytes, i, b'"');
                }
            }
            b'\'' => {
                // A char literal closes within a few bytes ('x', '\n', '\u{..}', 'é');
                // a lifetime does not.
                let close = bytes[i + 1..]
                    .iter()
                    .take(12)
                    .position(|&b| b == b'\'' || b == b'\n');
                let is_char = matches!(close, Some(n) if bytes[i + 1 + n] == b'\''
                    && (n == 1 || bytes[i + 1] == b'\\' || !bytes[i + 1].is_ascii()));
                if is_char {
                    i = literal_end(bytes, i, b'\'');
                }
            }
            b'{' => depth += 1,
            b'}' if depth == 0 => return i,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            b';' | b',' if depth == 0 => return i + 1,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// The index of the quote closing the literal opened at `start`, escapes skipped.
fn literal_end(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() && bytes[i] != quote {
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }
    i
}

/// The dependencies of `Cargo.toml`, as crate names (`feed-rs` → `feed_rs`).
fn dependencies(manifest: &str) -> Vec<String> {
    let mut section = "";
    let mut names = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        } else if section == "[dependencies]"
            && let Some((name, _)) = line.split_once('=')
            && !line.starts_with('#')
        {
            names.push(name.trim().replace('-', "_"));
        }
    }
    names
}

/// `path` as a path of its own, not the end of a longer one (`x::path`, `my_path`).
fn contains_path(code: &str, path: &str) -> bool {
    code.match_indices(path).any(|(i, _)| {
        code[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == ':'))
    })
}

/// The source without its `//` comments, so prose may name what code may not.
/// A `//` right after a `:` is a URL in a string, not a comment.
fn strip_comments(source: &str) -> String {
    source
        .lines()
        .map(|line| {
            let mut from = 0;
            while let Some(i) = line[from..].find("//").map(|i| i + from) {
                if !line[..i].ends_with(':') {
                    return &line[..i];
                }
                from = i + 2;
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn the_sources_keep_to_their_boundaries() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let dependencies = dependencies(&manifest);

    let unplaced: Vec<&String> = dependencies
        .iter()
        .filter(|d| !CRATES.iter().any(|(name, ..)| name == *d))
        .collect();
    assert!(
        unplaced.is_empty(),
        "dependencies with no place in tests/architecture.rs's CRATES: {unplaced:?}"
    );

    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    rust_files(&root.join("examples"), &mut files);
    assert!(files.len() > 10, "found only {} source files", files.len());

    let mut found = Vec::new();
    for path in files {
        let file = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        found.extend(violations(
            &file,
            &std::fs::read_to_string(&path).unwrap(),
            &dependencies,
        ));
    }
    assert!(found.is_empty(), "\n{}\n", found.join("\n"));
}

// ── probes: each rule catches what it is meant to ────────────────────────────

fn deps() -> Vec<String> {
    CRATES.iter().map(|(name, ..)| name.to_string()).collect()
}

fn probe(file: &str, source: &str) -> Vec<String> {
    violations(file, source, &deps())
}

#[test]
fn shared_may_not_import_either_program() {
    assert_eq!(
        probe("src/shared/db.rs", "use crate::tui::app::App;").len(),
        1
    );
    assert_eq!(
        probe("src/shared/db.rs", "fn f() { crate::daemon::rss::run(); }").len(),
        1
    );
    assert!(probe("src/shared/db.rs", "use crate::shared::models::Item;").is_empty());
}

#[test]
fn daemon_and_tui_may_not_import_each_other() {
    assert_eq!(probe("src/daemon/rss.rs", "use crate::tui::ui;").len(), 1);
    assert_eq!(probe("src/tui/app.rs", "use crate::daemon::brew;").len(), 1);
    assert_eq!(
        probe("src/bin/daemon.rs", "use ma_veille::tui::app::App;").len(),
        1
    );
    assert_eq!(
        probe("src/bin/tui.rs", "use ma_veille::daemon::rss;").len(),
        1
    );
    assert!(probe("src/tui/app.rs", "use crate::shared::db::Db;").is_empty());
}

#[test]
fn grouped_and_climbing_imports_are_refused() {
    assert_eq!(
        probe("src/tui/app.rs", "use crate::{daemon::brew};").len(),
        1
    );
    assert_eq!(
        probe("src/bin/tui.rs", "use ma_veille::{shared::db::Db};").len(),
        1
    );
    assert_eq!(
        probe("src/daemon/rss.rs", "use super::super::tui::ui;").len(),
        1
    );
}

#[test]
fn a_crate_outside_its_place_is_refused() {
    assert_eq!(
        probe("src/tui/app.rs", "use rusqlite::Connection;").len(),
        1
    );
    assert_eq!(
        probe("src/shared/models.rs", "fn f() { reqwest::get(u); }").len(),
        1
    );
    assert_eq!(
        probe("src/daemon/rss.rs", "use ratatui::style::Color;").len(),
        1
    );
    assert!(probe("src/shared/db.rs", "use rusqlite::Connection;").is_empty());
    // A path that only ends with the crate's name is not the crate.
    assert!(probe("src/tui/app.rs", "let d = Db::open();").is_empty());
}

#[test]
fn comments_and_urls_are_told_apart() {
    assert!(probe("src/shared/db.rs", "// unlike crate::tui, this…").is_empty());
    let url = r#"let u = "https://x"; use crate::tui::ui;"#;
    assert_eq!(probe("src/shared/db.rs", url).len(), 1);
}

#[test]
fn the_tui_reads_the_clock_only_through_app_now() {
    assert_eq!(probe("src/tui/ui.rs", "let t = Utc::now();").len(), 1);
    assert_eq!(
        probe("src/bin/tui.rs", "let t = chrono::Local::now();").len(),
        1
    );
    assert!(probe("src/tui/app.rs", "self.fixed_now.unwrap_or_else(Utc::now)").is_empty());
    assert!(
        probe(
            "src/tui/ui.rs",
            "fn f() {}\n#[cfg(test)]\nmod t { fn g() { Utc::now(); } }"
        )
        .is_empty()
    );
    assert!(probe("src/daemon/rss.rs", "let now = Utc::now();").is_empty());
}

#[test]
fn unit_test_files_keep_to_their_module_s_imports_only() {
    let clock = "fn f() { Utc::now(); eprintln!(); }";
    assert!(probe("src/tui/ui_tests.rs", clock).is_empty());
    assert!(probe("src/bin/tui_tests.rs", clock).is_empty());
    let db = "use rusqlite::Connection;";
    assert!(probe("src/shared/db_tests.rs", db).is_empty());
    assert_eq!(probe("src/tui/app_tests.rs", db).len(), 1);
    let daemon = "use ma_veille::daemon::rss;";
    assert_eq!(probe("src/bin/tui_tests.rs", daemon).len(), 1);
}

#[test]
fn a_tests_module_outside_cfg_test_is_refused() {
    assert_eq!(probe("src/shared/db.rs", "mod tests;").len(), 1);
    assert!(probe("src/shared/db.rs", "#[cfg(test)]\nmod tests;").is_empty());
    assert_eq!(probe("src/shared/db.rs", "pub mod db_tests;").len(), 1);
    let with_path = "#[path = \"tui_tests.rs\"]\nmod t;";
    assert_eq!(probe("src/bin/tui.rs", with_path).len(), 1);
    assert!(probe("src/bin/tui.rs", &format!("#[cfg(test)]\n{with_path}")).is_empty());
}

#[test]
fn dependencies_are_read_from_the_manifest() {
    let manifest = "[package]\nname = \"x\"\n[dependencies]\nfeed-rs = \"2\"\n# open = \"5\"\nserde = { version = \"1\" }\n[dev-dependencies]\ntempfile = \"3\"\n";
    assert_eq!(dependencies(manifest), vec!["feed_rs", "serde"]);
}

// Regression: everything after the first #[cfg(test)] was taken for test code, so a
// test-only item early in a file hid the production code below it from the rule.
#[test]
fn only_the_item_under_cfg_test_is_left_out() {
    let early_stub =
        "#[cfg(test)]\nfn stub() { let _ = Utc::now(); }\nfn prod() { let t = Utc::now(); }";
    assert_eq!(probe("src/bin/tui.rs", early_stub).len(), 1);
    let nested =
        "impl P {\n    #[cfg(test)]\n    fn colors(&self) {}\n    fn f() { Utc::now(); }\n}";
    assert_eq!(probe("src/tui/theme.rs", nested).len(), 1);
    let stub_decl = "#[cfg(test)]\nuse x::y;\nfn prod() { Local::now(); }";
    assert_eq!(probe("src/tui/ui.rs", stub_decl).len(), 1);
}

// Regression: only stdout prints were refused, but the TUI's stderr is the same
// terminal: an eprintln draws over the screen (a bug fixed once in mark-read).
#[test]
fn the_tui_does_not_print_to_the_terminal() {
    assert_eq!(
        probe("src/tui/app.rs", "fn f() { eprintln!(\"[tui] {e}\"); }").len(),
        1
    );
    assert_eq!(
        probe("src/bin/tui.rs", "fn f() { eprint!(\"x\"); }").len(),
        1
    );
    assert!(probe("src/daemon/rss.rs", "fn f() { eprintln!(\"[rss] x\"); }").is_empty());
    assert!(
        probe(
            "src/tui/ui.rs",
            "#[cfg(test)]\nmod t { fn g() { eprintln!(\"x\"); } }"
        )
        .is_empty()
    );
}

// Regression: the skipped test item ran past a field's `,` or its struct's `}`, and a
// brace in a string or char literal threw the count off, hiding the code after it.
#[test]
fn a_test_item_ends_where_rust_ends_it() {
    let field = "struct App {\n    #[cfg(test)]\n    probe: u8,\n    real: u8,\n}\nimpl App { fn f() { eprintln!(\"x\"); } }";
    assert_eq!(probe("src/tui/app.rs", field).len(), 1);
    let last_field = "struct A {\n    #[cfg(test)]\n    probe: u8\n}\nfn f() { Utc::now(); }";
    assert_eq!(probe("src/tui/ui.rs", last_field).len(), 1);
    let char_brace = "#[cfg(test)]\nfn b() -> char { '{' }\nfn prod() { Utc::now(); }";
    assert_eq!(probe("src/tui/ui.rs", char_brace).len(), 1);
    let str_brace =
        "#[cfg(test)]\nfn b() -> &'static str { \"{{\\\"}\" }\nfn prod() { Utc::now(); }";
    assert_eq!(probe("src/tui/ui.rs", str_brace).len(), 1);
    let lifetime = "#[cfg(test)]\nfn b<'a>(x: &'a str) -> &'a str { x }\nfn prod() { Utc::now(); }";
    assert_eq!(probe("src/tui/ui.rs", lifetime).len(), 1);
    let raw = "#[cfg(test)]\nfn b() -> &'static str { r#\"a \" {\"# }\nfn prod() { Utc::now(); }";
    assert_eq!(probe("src/tui/ui.rs", raw).len(), 1);
}
