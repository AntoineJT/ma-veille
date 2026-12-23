// SPDX-License-Identifier: GPL-3.0-or-later

// No unsafe code in the library: Cargo.toml denies it, this forbids allowing it here.
#![forbid(unsafe_code)]

// What both programs use: the data model, the config file and the database.
pub mod shared;
// The background service's sources: the Homebrew watcher and the RSS poller.
pub mod daemon;
// The terminal UI: its state, its themes, its drawing and its input events.
pub mod tui;

/// Whether the command line asks for the version (`--version` or `-V`).
///
/// Checked by both binaries before reading the config or opening the database, so
/// `ma-veille --version` works on a machine that has neither — Homebrew's formula
/// test relies on it.
pub fn version_requested<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .skip(1)
        .any(|a| matches!(a.as_ref(), "--version" | "-V"))
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
