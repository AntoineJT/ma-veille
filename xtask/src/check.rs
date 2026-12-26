// SPDX-License-Identifier: GPL-3.0-or-later

//! The checks of the CI that this machine can run, and those of a release.
//!
//! ```sh
//! cargo xtask check                  # one OK, KO or SKIP line per check; exits 1 if one failed
//! cargo xtask check format clippy    # only these, as before a commit (lefthook.yml)
//! cargo xtask release-check          # all of them on a commit, then what the CI cannot run
//! ```
//!
//! A check that fails prints the end of its output, whole in `target/checks/`. They need
//! cargo-deny and cargo-about (`mise install`), and what `tests/e2e/run.sh` needs.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, exit};

const NOTICES: &str = "THIRD-PARTY-NOTICES.md";
const CHECKS: [&str; 6] = [
    "format",
    "clippy",
    "tests",
    "screenshots",
    "dependencies",
    "notices",
];
/// What the CI cannot run: this machine's Homebrew cache, and the app on macOS.
const RELEASE_CHECKS: [&str; 2] = ["homebrew-cache", "e2e"];
/// Lines printed of a failed check's output.
const SHOWN: usize = 40;

/// Runs the checks named, or every one the CI runs too.
pub fn run(names: &[&str]) {
    if let Some(unknown) = names.iter().find(|name| !CHECKS.contains(name)) {
        eprintln!("no check named {unknown}: {}", CHECKS.join(", "));
        exit(2);
    }
    let root = enter_root();
    // Several worktrees look alike: say which files were checked.
    let changed = match git(&["status", "--porcelain"]).as_str() {
        "" => "",
        _ => ", with uncommitted changes",
    };
    let commit = git(&["rev-parse", "--short", "HEAD"]);
    println!("{} at {commit}{changed}", root.display());
    let names = if names.is_empty() { &CHECKS } else { names };
    if !all_pass(names) {
        exit(1);
    }
}

pub fn release() {
    enter_root();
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

    let passed = all_pass(&[&CHECKS[..], &RELEASE_CHECKS].concat());
    let unchanged = state() == commit;
    if !unchanged {
        println!("KO  the commit or its files changed during the checks: run them again");
    }
    if !(passed && unchanged) {
        exit(1);
    }
}

fn enter_root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    std::env::set_current_dir(root).unwrap();
    root.to_path_buf()
}

/// Runs every check, even after one failed: a single run then tells all there is to fix.
fn all_pass(names: &[&str]) -> bool {
    let logs = Path::new("target/checks");
    fs::create_dir_all(logs).unwrap();
    let mut passed = true;
    for name in names {
        if let Some(reason) = skipped(name) {
            println!("SKIP {name}: {reason}");
            continue;
        }
        let log = logs.join(format!("{name}.log"));
        if passes(name, logs, &log) {
            println!("OK  {name}");
        } else {
            println!("KO  {name}: {}", log.display());
            let output = fs::read_to_string(&log).unwrap();
            let lines: Vec<&str> = output.lines().collect();
            for line in &lines[lines.len().saturating_sub(SHOWN)..] {
                println!("    {line}");
            }
            passed = false;
        }
    }
    passed
}

/// Why this system cannot run a check. Every one of `CHECKS` runs on every system.
fn skipped(name: &str) -> Option<&'static str> {
    match name {
        "homebrew-cache" if Command::new("brew").arg("--version").output().is_err() => {
            Some("Homebrew is not installed here")
        }
        "e2e" if cfg!(windows) => Some("it drives a terminal of macOS or Linux"),
        _ => None,
    }
}

fn passes(name: &str, logs: &Path, log: &Path) -> bool {
    let run = |command: &str| logged(command, &[], log);
    match name {
        "format" => run("cargo fmt --check"),
        "clippy" => run("cargo clippy --quiet --locked --all-targets -- -D warnings"),
        "tests" => run("cargo test --locked"),
        "screenshots" => run("cargo xtask screenshots --check"),
        "dependencies" => run("cargo deny check"),
        "notices" => {
            let fresh = logs.join(NOTICES);
            let about = "cargo about generate THIRD-PARTY-NOTICES.md.hbs -o";
            if !logged(about, &[&fresh], log) {
                return false;
            }
            let same = fs::read(&fresh).unwrap() == fs::read(NOTICES).unwrap();
            if !same {
                let fix = format!("{NOTICES} is stale, write it again: {about} {NOTICES}\n");
                fs::write(log, fix).unwrap();
            }
            same
        }
        // Run by its name: once renamed, no test would run, and cargo would say that all is well.
        "homebrew-cache" => {
            run("cargo test --locked -p ma-veille-daemon -- --ignored real_homebrew_cache")
                && fs::read_to_string(log)
                    .unwrap()
                    .contains("test result: ok. 1 passed")
        }
        "e2e" => logged("tests/e2e/run.sh --work", &[&logs.join("e2e")], log),
        _ => unreachable!("{name} is in neither list of checks"),
    }
}

fn git(args: &[&str]) -> String {
    let output = Command::new("git").args(args).output().unwrap();
    assert!(output.status.success(), "git {} failed", args.join(" "));
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// Runs `command`, then the arguments that may hold a space, with its output in `log`.
/// Whether it succeeded: a program that is not installed did not, and the log says so.
fn logged(command: &str, more: &[&Path], log: &Path) -> bool {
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
