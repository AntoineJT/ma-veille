// SPDX-License-Identifier: GPL-3.0-or-later

//! How much work the daemon does at each `brew update` and each time it fetches the feeds.
//! See `crates/tui/benches/speed.rs`.

#![expect(clippy::unwrap_used, reason = "a benchmark that fails is a panic")]
#![expect(clippy::disallowed_methods, reason = "gungraun reads its own options")]

use chrono::DateTime;
use gungraun::Dhat;
use gungraun::prelude::*;
use ma_veille_core::db::Db;
use ma_veille_core::models::{NewItem, SourceKind};
use reqwest::Url;
use serde_json::{Map, Value, json};
use tempfile::TempDir;

// The daemon is a program, with no library to call.
#[path = "../src/brew.rs"]
#[expect(dead_code, reason = "only the reading of the catalogue is measured")]
mod brew;
#[path = "../src/config_watch.rs"]
#[expect(dead_code, reason = "the Homebrew watcher uses one function of it")]
mod config_watch;
#[path = "../src/rss.rs"]
#[expect(
    dead_code,
    unused_imports,
    reason = "only the reading of a feed is measured"
)]
mod rss;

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

/// A feed of 100 posts, given whole as many blogs do.
fn feed() -> (String, Url) {
    let content = "<p>What it is &amp; what it <em>does</em>, with \
        <a href=\"/more\">a link</a> to read more about it.</p>"
        .repeat(50);
    let post = |n: i64| {
        format!(
            "<item><title>Some news worth reading, number {n}</title><guid>post-{n}</guid>\
             <link>https://example.com/{n}</link>\
             <pubDate>Mon, 21 Dec 2026 10:00:00 +0000</pubDate>\
             <description><![CDATA[{content}]]></description></item>"
        )
    };
    let posts: String = (0..100).map(post).collect();
    let feed =
        format!("<rss version=\"2.0\"><channel><title>A blog</title>{posts}</channel></rss>");
    (feed, Url::parse("https://example.com/feed.xml").unwrap())
}

#[library_benchmark]
#[bench::feed(setup = feed)]
fn read_a_feed((feed, address): (String, Url)) -> Vec<NewItem> {
    let items = rss::parse(feed.as_bytes(), &address, "A blog").unwrap();
    assert_eq!(items.len(), 100);
    items
}

/// A database of 10,000 items, and the 1,000 of them that the feeds still list.
fn known_items() -> (Db, Vec<NewItem>) {
    let item = |n: i64| NewItem {
        guid: format!("item-{n}"),
        known_by_link: false,
        source_name: format!("Source {}", n % 10),
        title: Some(format!("Some news worth reading, number {n}")),
        url: Some(format!("https://example.com/{n}")),
        summary: Some("<p>What it is about, in a <em>few</em> words.</p>".repeat(5)),
        published_at: DateTime::from_timestamp(n * 60, 0),
        fetched_at: DateTime::UNIX_EPOCH,
        kind: SourceKind::Rss,
    };
    let mut items: Vec<NewItem> = (0..10_000).map(item).collect();
    let db = Db::open_in_memory().unwrap();
    assert_eq!(db.daemon().insert_items(&items, "bench"), 10_000);
    (db, items.split_off(9_000))
}

#[library_benchmark]
#[bench::items(setup = known_items)]
fn store_1000_known_items((db, items): (Db, Vec<NewItem>)) -> (Db, Vec<NewItem>) {
    assert_eq!(db.daemon().insert_items(&items, "bench"), 0);
    (db, items)
}

library_benchmark_group!(
    name = daemon,
    benchmarks = [
        read_the_homebrew_catalogue,
        read_a_feed,
        store_1000_known_items
    ]
);
main!(
    config = LibraryBenchmarkConfig::default().tool(Dhat::default()),
    library_benchmark_groups = daemon
);
