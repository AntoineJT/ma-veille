// SPDX-License-Identifier: GPL-3.0-or-later

//! The docs name files and functions so a reader can find them: a rename that
//! forgets the docs fails here instead of leaving them pointing at nothing.

#![expect(clippy::unwrap_used, reason = "a panic here is a failed test")]

use std::path::Path;

/// The Markdown files whose references are checked.
fn docs(root: &Path) -> Vec<(String, String)> {
    let mut files = vec!["CLAUDE.md".to_string(), "README.md".to_string()];
    // What an agent follows step by step.
    let shared = tracked(root).unwrap_or_default(); // not a contributor's own ones
    let skills = shared
        .lines()
        .filter(|f| f.starts_with(".claude/skills/") && f.ends_with("/SKILL.md"))
        .map(String::from);
    let mut in_docs: Vec<String> = std::fs::read_dir(root.join("docs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .map(|p| format!("docs/{}", p.file_name().unwrap().to_string_lossy()))
        .collect();
    in_docs.sort();
    files.extend(in_docs);
    files.extend(skills);
    files
        .into_iter()
        .map(|f| {
            let text = std::fs::read_to_string(root.join(&f)).unwrap();
            (f, text)
        })
        .collect()
}

const ROOTS: &[&str] = &[
    "crates/",
    "xtask/",
    "tests/",
    "docs/",
    "packaging/",
    ".github/",
    ".claude/",
    ".cargo/",
];

/// Repository paths cited in `text`: words starting with one of `ROOTS`, without
/// trailing punctuation. A glob or a placeholder (`*`, `<…>`) is not a path.
fn cited_paths(text: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || "`()[]\"'".contains(c)) {
        let Some(at) = ROOTS.iter().filter_map(|r| word.find(r)).min() else {
            continue;
        };
        // `ma-veille/src/…` or `https://…/docs/…` is not a path of this repository.
        if at > 0 {
            continue;
        }
        let path = word.trim_end_matches(['.', ',', ':', ';']);
        if !path.contains(['*', '<', '{']) {
            paths.push(path.to_string());
        }
    }
    paths
}

/// Functions and fields cited in backticks as `Type::name`, `Type.name` or `name()`.
fn cited_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for (i, quoted) in text.split('`').enumerate() {
        // With a `/`, a path: `Formula/ma-veille.rb` is no field.
        if i % 2 == 0 || quoted.contains(|c: char| c.is_whitespace() || c == '/') {
            continue;
        }
        let (body, call) = match quoted.strip_suffix("()") {
            Some(body) => (body, true),
            None => (quoted, false),
        };
        let member = match body.rsplit_once("::").or_else(|| body.rsplit_once('.')) {
            Some((owner, member)) if owner.starts_with(char::is_uppercase) => member,
            _ if call => body,
            _ => continue,
        };
        let is_name = member.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
            && member
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
        // `Cargo.toml`, `Cargo.lock`: a file, not a field.
        let is_extension =
            ["toml", "lock", "md", "rs", "json", "yml", "sh", "txt"].contains(&member);
        if is_name && !is_extension {
            names.push(member.to_string());
        }
    }
    names
}

fn sources(dir: &Path, out: &mut String) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&std::fs::read_to_string(&path).unwrap());
        }
    }
}

/// Whether `name` is declared in `code` as a function or a struct field.
fn declares(code: &str, name: &str) -> bool {
    let ends_word = |rest: &str| rest.starts_with(|c: char| !(c.is_alphanumeric() || c == '_'));
    code.match_indices(&format!("fn {name}"))
        .any(|(i, m)| ends_word(&code[i + m.len()..]))
        || code.lines().any(|l| {
            let l = l.trim_start().trim_start_matches("pub ");
            l.strip_prefix(name)
                .is_some_and(|rest| rest.starts_with(':'))
        })
}

/// The files git tracks, one per line. `None` in a source archive, which has no `.git`.
fn tracked(root: &Path) -> Option<String> {
    if !root.join(".git").exists() {
        return None;
    }
    let output = std::process::Command::new("git")
        .args(["ls-files"])
        .current_dir(root)
        .output()
        .unwrap_or_else(|e| panic!("git ls-files: {e}"));
    assert!(output.status.success(), "git ls-files: {output:?}");
    Some(String::from_utf8(output.stdout).unwrap())
}

/// Whether `path` is one of the `tracked` files, or a folder of theirs.
fn is_tracked(tracked: &str, path: &str) -> bool {
    let path = path.trim_end_matches('/');
    tracked.lines().any(|file| {
        file.strip_prefix(path)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

// Tracked, not only there: an ignore rule once left `.cargo/config.toml` out of its
// commit, and `cargo xtask` worked on the machine that had the file and nowhere else.
#[test]
fn every_path_the_docs_cite_is_tracked() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let tracked = tracked(root);
    let mut missing = Vec::new();
    for (file, text) in docs(root) {
        for path in cited_paths(&text) {
            let found = match &tracked {
                Some(files) => is_tracked(files, &path),
                None => root.join(&path).exists(),
            };
            if !found {
                missing.push(format!("{file}: {path}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "paths that git does not track (a new file needs `git add`):\n{}",
        missing.join("\n")
    );
}

#[test]
fn every_function_and_field_the_docs_cite_exists() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut code = String::new();
    sources(&root.join("crates"), &mut code);
    let mut missing = Vec::new();
    for (file, text) in docs(root) {
        for name in cited_names(&text) {
            if !declares(&code, &name) {
                missing.push(format!("{file}: {name}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "names declared nowhere in crates/:\n{}",
        missing.join("\n")
    );
}

/// The keys of config.toml with their section, `("[brew]", "enabled")`: `Config` names
/// the sections, and the struct of each one holds its keys.
fn config_keys(code: &str) -> Vec<(String, &str)> {
    let fields = |name: &str| -> Vec<(&str, &str)> {
        let start = format!("pub struct {name} {{");
        code.lines()
            .skip_while(|l| *l != start)
            .take_while(|l| *l != "}")
            .filter_map(|l| l.strip_prefix("    pub ")?.split_once(": "))
            .collect()
    };
    let mut keys = Vec::new();
    for (section, kind) in fields("Config") {
        let kind = kind.trim_end_matches(',');
        let (header, name) = match kind.strip_prefix("Vec<") {
            Some(item) => (format!("[[{section}]]"), item.trim_end_matches('>')),
            None => (format!("[{section}]"), kind),
        };
        let found = fields(name);
        assert!(!found.is_empty(), "no field read for {header} ({name})");
        keys.extend(found.into_iter().map(|(key, _)| (header.clone(), key)));
    }
    keys
}

/// Whether the table of `section` in docs/configuration.md has a row for `key`.
fn documents(reference: &str, section: &str, key: &str) -> bool {
    reference
        .split("\n## ")
        .filter(|part| part.starts_with(&format!("`{section}`")))
        .any(|part| part.contains(&format!("\n| `{key}` |")))
}

/// Whether config.toml.example sets `key` in `section`, or has it as a section of its own
/// (`[app.backgrounds]`), commented out or not.
fn shows(example: &str, section: &str, key: &str) -> bool {
    let own_section = section.replace(']', &format!(".{key}]"));
    let mut current = "";
    example.lines().any(|line| {
        let line = line.trim_start_matches(['#', ' ']);
        if line.starts_with('[') {
            current = line.trim_end();
        }
        current == own_section
            || current == section
                && line
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

#[test]
fn every_config_key_is_documented_and_in_the_example() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap();
    let (reference, example) = (read("docs/configuration.md"), read("config.toml.example"));
    let code = read("crates/core/src/config.rs");
    let keys = config_keys(&code);
    assert!(!keys.is_empty(), "no section read from config.rs");
    for (section, key) in keys {
        assert!(
            documents(&reference, &section, key),
            "{key} is missing from the {section} table of docs/configuration.md"
        );
        assert!(
            shows(&example, &section, key),
            "{key} is missing from {section} in config.toml.example"
        );
    }
}

// ── probes ───────────────────────────────────────────────────────────────────

#[test]
fn paths_are_read_out_of_prose_and_links() {
    let text = "In `crates/tui/src/app.rs`, see [docs](docs/features.md). Also crates/tui/src/lib.rs, \
                not ma-veille/crates/x.rs, nor `docs/*.svg` or https://x.org/docs/y.";
    assert_eq!(
        cited_paths(text),
        vec![
            "crates/tui/src/app.rs",
            "docs/features.md",
            "crates/tui/src/lib.rs"
        ]
    );
}

#[test]
fn a_path_is_tracked_as_a_file_or_a_folder() {
    let tracked = "crates/tui/src/app.rs\ndocs/features.md\n";
    for path in ["docs/features.md", "crates/tui/", "crates/tui/src"] {
        assert!(is_tracked(tracked, path), "{path}");
    }
    for path in ["docs/feat", "crates/t", "docs/other.md"] {
        assert!(!is_tracked(tracked, path), "{path}");
    }
}

// `enabled` is a key of two sections: one of them must not stand for the other.
#[test]
fn a_config_key_belongs_to_its_section() {
    let code = "pub struct Config {\n    pub brew: Brew,\n    pub feeds: Vec<Feed>,\n}\n\
                pub struct Brew {\n    pub on: bool,\n}\npub struct Feed {\n    pub on: bool,\n}\n";
    let keys = config_keys(code);
    assert_eq!(
        keys,
        vec![("[brew]".into(), "on"), ("[[feeds]]".into(), "on")]
    );
    let docs = "# Config\n\n## `[brew]`\n\n| `off` | x |\n\n## `[[feeds]]`\n\n| `on` | x |\n";
    assert!(!documents(docs, "[brew]", "on"));
    assert!(documents(docs, "[[feeds]]", "on"));
    let example = "[brew]\noff = 1\n\n# [[feeds]]\n# on = true\n";
    assert!(!shows(example, "[brew]", "on"));
    assert!(shows(example, "[[feeds]]", "on"));
}

#[test]
fn names_are_read_out_of_backticks() {
    let text = "`App::apply_reload`, `App.configured_feeds`, `filtered_items()`, \
                `Cargo.toml`, `Formula/ma-veille.rb`, `Reload`, `cargo test`, `main()`";
    assert_eq!(
        cited_names(text),
        vec!["apply_reload", "configured_feeds", "filtered_items", "main"]
    );
}

#[test]
fn a_name_must_be_declared_whole() {
    let code = "pub fn now_or_never() {}\n    pub last_seen_id: Option<i64>,\nfn run() {}";
    assert!(!declares(code, "now"));
    assert!(declares(code, "last_seen_id"));
    assert!(declares(code, "run"));
}
