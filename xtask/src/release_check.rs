// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether the current commit can be released: what the CI checks, then what it cannot run,
//! this machine's Homebrew cache and the app on macOS.
//!
//! ```sh
//! cargo xtask release-check   # one OK or KO line per check; exits 1 if one failed
//! ```
//!
//! Each check writes its output to `target/release-check/`. It needs cargo-deny and
//! cargo-about (`mise install`), and what `tests/e2e/run.sh` needs.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, exit};

const NOTICES: &str = "THIRD-PARTY-NOTICES.md";

pub fn run() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    std::env::set_current_dir(root).unwrap();
    // New files too: a module never added would build here, and not from the commit.
    let state = || git(&["rev-parse", "HEAD"]) + &git(&["status", "--porcelain"]);
    let commit = git(&["rev-parse", "HEAD"]);
    if state() != commit {
        eprintln!("the working tree has uncommitted changes: commit or set them aside first");
        exit(2);
    }
    let gap = git(&["rev-list", "--left-right", "--count", "HEAD...origin/main"]);
    let (ahead, behind) = gap.split_once('\t').unwrap();
    println!("HEAD vs origin/main: ahead {ahead}, behind {behind} (as last fetched)");

    let logs = PathBuf::from("target/release-check");
    fs::create_dir_all(&logs).unwrap();
    let notices = logs.join(NOTICES);
    let e2e = logs.join("e2e");
    let (notices, e2e) = (notices.to_str().unwrap(), e2e.to_str().unwrap());

    let mut failed = false;
    let mut check = |name: &str, command: &str, more: &[&str], holds: &dyn Fn(&str) -> bool| {
        let log = logs.join(format!("{name}.log"));
        let passed = logged(command, more, &log) && holds(&fs::read_to_string(&log).unwrap());
        if passed {
            println!("OK  {name}");
        } else {
            println!("KO  {name}: see {}", log.display());
            failed = true;
        }
    };
    let always = |_: &str| true;
    check("format", "cargo fmt --check", &[], &always);
    let clippy = "cargo clippy --locked --all-targets -- -D warnings";
    check("clippy", clippy, &[], &always);
    check("tests", "cargo test --locked", &[], &always);
    // Run by its name: once renamed, no test would run, and cargo would say that all is well.
    let homebrew = "cargo test --locked -p ma-veille-daemon -- --ignored real_homebrew_cache";
    check("homebrew-cache", homebrew, &[], &|log| {
        log.contains("test result: ok. 1 passed")
    });
    let screenshots = "cargo xtask screenshots --check";
    check("screenshots", screenshots, &[], &always);
    check("dependencies", "cargo deny check", &[], &always);
    let about = "cargo about generate THIRD-PARTY-NOTICES.md.hbs -o";
    check("notices", about, &[notices], &|_| {
        fs::read(notices).unwrap() == fs::read(NOTICES).unwrap()
    });
    check("e2e", "tests/e2e/run.sh --work", &[e2e], &always);

    if state() != commit {
        println!("KO  the commit or its files changed during the checks: run them again");
        failed = true;
    }
    if failed {
        exit(1);
    }
}

fn git(args: &[&str]) -> String {
    let output = Command::new("git").args(args).output().unwrap();
    assert!(output.status.success(), "git {} failed", args.join(" "));
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// Runs `command`, then the arguments that may hold a space, with its output in `log`.
/// Whether it succeeded: a program that is not installed did not, and the log says so.
fn logged(command: &str, more: &[&str], log: &Path) -> bool {
    let file = File::create(log).unwrap();
    let mut words = command.split(' ');
    let status = Command::new(words.next().unwrap())
        .args(words)
        .args(more)
        .stdout(file.try_clone().unwrap())
        .stderr(file)
        .status();
    match status {
        Ok(status) => status.success(),
        Err(e) => {
            fs::write(log, format!("cannot run {command}: {e}\n")).unwrap();
            false
        }
    }
}
