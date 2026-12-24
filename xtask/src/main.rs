// SPDX-License-Identifier: GPL-3.0-or-later

#![expect(
    clippy::unwrap_used,
    clippy::print_stdout,
    reason = "a developer tool: a failure is a panic with its message, and it prints the files it writes"
)]

//! The repository's own tools: `cargo xtask <command>`.

mod screenshots;

const USAGE: &str = "usage: cargo xtask screenshots [--check]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["screenshots"] => screenshots::run(false),
        ["screenshots", "--check"] => screenshots::run(true),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}
