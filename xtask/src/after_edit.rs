// SPDX-License-Identifier: GPL-3.0-or-later

//! Formats and lints after an agent edits a Rust file. Claude Code runs it after each Edit
//! or Write (`.claude/settings.json`), with its call as JSON on stdin; a failure is what
//! shows the errors to Claude, and the edit itself stays.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, exit};

/// Lines of errors shown: the first ones usually cause the others.
const SHOWN: usize = 60;

pub fn run() {
    let call: serde_json::Value = serde_json::from_reader(std::io::stdin()).unwrap();
    let Some(file) = call["tool_input"]["file_path"].as_str().map(Path::new) else {
        return;
    };
    if file.extension() != Some(OsStr::new("rs")) || !file.exists() {
        return;
    }
    // The file's own worktree, not the session's: they often differ. Another repository is
    // left alone.
    let folder = file.parent().unwrap();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repository = |folder| git_path(folder, "--git-common-dir");
    if repository(folder).is_none() || repository(folder) != repository(here) {
        return;
    }
    let root = git_path(folder, "--show-toplevel").unwrap();

    let clippy = "clippy --quiet --locked --all-targets -- -D warnings";
    for command in ["fmt", clippy] {
        let output = Command::new("cargo")
            .args(command.split(' '))
            .current_dir(&root)
            .output()
            .unwrap();
        if !output.status.success() {
            let place = root.display();
            eprintln!(
                "cargo {command} fails in {place}. Fix it now, or go on if your next edit does:"
            );
            let errors = String::from_utf8_lossy(&output.stderr);
            for line in errors.lines().take(SHOWN) {
                eprintln!("{line}");
            }
            exit(2);
        }
    }
}

/// What `git rev-parse` answers from `folder`; `None` outside a repository.
fn git_path(folder: &Path, question: &str) -> Option<PathBuf> {
    let output = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", question])
        .current_dir(folder)
        .output()
        .unwrap();
    let path = String::from_utf8(output.stdout).unwrap();
    output.status.success().then(|| PathBuf::from(path.trim()))
}
