// SPDX-License-Identifier: GPL-3.0-or-later

//! The options of `ma-veille`, run as from a shell. Not on Windows, where the
//! home cannot be moved to a temporary folder.

#![cfg(unix)]
#![expect(clippy::unwrap_used, reason = "a failure here fails the test")]

use std::process::{Command, Output};

/// With an empty folder as home: an option must need no config and no database.
fn ma_veille(option: &str) -> (Output, tempfile::TempDir) {
    let home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_ma-veille"))
        .arg(option)
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .output()
        .unwrap();
    (output, home)
}

// The end-to-end test and Homebrew's formula test read this line.
#[test]
fn version_is_printed_with_the_name_of_the_program() {
    let (output, _home) = ma_veille("--version");
    let expected = concat!("ma-veille ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

/// Regression: only `--version` was looked at, so `--help` or a typo opened the interface.
#[test]
fn an_unknown_option_is_refused() {
    let (output, home) = ma_veille("--bogus");
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("--bogus")
    );
    let left = std::fs::read_dir(home.path()).unwrap().count();
    assert_eq!(left, 0, "it started: there are files in the home");
}
