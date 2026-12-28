// SPDX-License-Identifier: GPL-3.0-or-later

#![expect(
    clippy::unwrap_used,
    clippy::print_stdout,
    reason = "a developer tool: a failure is a panic with its message, and it prints what it writes or checks"
)]

//! The repository's own tools: `cargo xtask <command>`.

mod after_edit;
mod check;
mod update;

const USAGE: &str = "usage: cargo xtask check [name…]\n       cargo xtask screenshots [--check]\n       cargo xtask release-check\n       cargo xtask check-update COMMIT\n       cargo xtask after-edit < CALL.json";

fn main() {
    // Cargo mixes up worktrees that share a target folder: it can run the program, or skip
    // the tests, of another one, and say that all is well.
    let built_from = env!("CARGO_MANIFEST_DIR");
    let run_from = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    // Compared as folders, since Windows writes the same path in several ways.
    if same_file(built_from) != same_file(&run_from) {
        eprintln!("built from {built_from}, run from {run_from}: the folder moved, or two");
        eprintln!("checkouts share a target folder. Unset CARGO_TARGET_DIR if it is set, then");
        eprintln!("run `cargo clean`.");
        std::process::exit(2);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["screenshots"] => screenshots(&[]),
        ["screenshots", "--check"] => screenshots(&["--check"]),
        ["check", ref names @ ..] => check::run(names),
        ["release-check"] => check::release(),
        ["check-update", before] => update::check(before),
        ["after-edit"] => after_edit::run(),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}

/// `None` once the folder is gone.
fn same_file(folder: &str) -> Option<std::path::PathBuf> {
    std::fs::canonicalize(folder).ok()
}

/// Apart from the other tools, as it is built with the app.
fn screenshots(args: &[&str]) {
    let run = "run --quiet --locked --package xtask-screenshots --";
    let status = std::process::Command::new("cargo")
        .args(run.split(' '))
        .args(args)
        .status()
        .unwrap();
    std::process::exit(status.code().unwrap_or(1));
}
