// SPDX-License-Identifier: GPL-3.0-or-later

//! How much work the daemon does to read Homebrew's catalogue, at each `brew update`. See
//! `crates/tui/benches/speed.rs`.

#![expect(clippy::unwrap_used, reason = "a benchmark that fails is a panic")]
#![expect(clippy::disallowed_methods, reason = "gungraun reads its own options")]

use gungraun::prelude::*;
use serde_json::{Map, Value, json};
use tempfile::TempDir;

// The daemon is a program, with no library to call.
#[path = "../src/brew.rs"]
#[expect(dead_code, reason = "only the reading of the catalogue is measured")]
mod brew;

/// Homebrew's cache with a catalogue of the size of the real one.
fn cache() -> TempDir {
    let formulae: Map<String, Value> = (0..8_000)
        .map(|n| {
            let formula = json!({
                "desc": "Tool that does one thing",
                "homepage": format!("https://example.com/{n}"),
                "license": {":any_of": ["MIT", "Apache-2.0"]},
                "stable_version": "1.2.3",
                "stable_dependencies": ["openssl@3", {"pkgconf": ":build"}],
            });
            (format!("formula-{n}"), formula)
        })
        .collect();
    let casks: Map<String, Value> = (0..7_000)
        .map(|n| {
            let cask = json!({
                "desc": "App that does one thing",
                "homepage": format!("https://example.com/{n}"),
                "version": "1.2.3",
            });
            (format!("cask-{n}"), cask)
        })
        .collect();
    let payload = json!({"formulae": formulae, "casks": casks}).to_string();
    let folder = TempDir::new().unwrap();
    std::fs::create_dir(folder.path().join("internal")).unwrap();
    let file = folder.path().join("internal/packages.bench.jws.json");
    std::fs::write(file, json!({"payload": payload}).to_string()).unwrap();
    folder
}

#[library_benchmark]
#[bench::packages(setup = cache)]
fn read_the_homebrew_catalogue(folder: TempDir) -> (TempDir, brew::BrewMetadata) {
    let metadata = brew::load_brew_metadata(folder.path());
    (folder, metadata)
}

library_benchmark_group!(name = daemon, benchmarks = read_the_homebrew_catalogue);
main!(library_benchmark_groups = daemon);
