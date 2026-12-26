// SPDX-License-Identifier: GPL-3.0-or-later

//! Where things go in `crates/`, which no lint checks.

#![expect(clippy::unwrap_used, reason = "a panic here is a failed test")]

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

// Their file's name keeps the tests out of the coverage (sonar-project.properties).
#[test]
fn unit_tests_are_in_a_file_of_their_own() {
    let crates = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut files = Vec::new();
    for entry in std::fs::read_dir(crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    assert!(!files.is_empty());
    let misplaced: Vec<String> = files
        .iter()
        .filter(|f| !f.to_string_lossy().ends_with("_tests.rs"))
        .filter(|f| {
            let code = std::fs::read_to_string(f).unwrap();
            code.lines().any(|line| {
                let line = line.trim();
                line == "#[test]" || line.starts_with("#[tokio::test")
            })
        })
        .map(|f| f.display().to_string())
        .collect();
    assert!(
        misplaced.is_empty(),
        "tests inside the code: move them to a file beside it, `foo_tests.rs` for `foo.rs`, \
         declared with #[path] (see the end of crates/core/src/db.rs):\n{}",
        misplaced.join("\n")
    );
}
