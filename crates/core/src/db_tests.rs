// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::models::{NewItem, SourceKind};
use chrono::{DateTime, Utc};
use std::time::{Duration, Instant};

fn item(guid: &str, source: &str, kind: SourceKind) -> NewItem {
    NewItem {
        guid: guid.to_string(),
        known_by_link: false,
        source_name: source.to_string(),
        title: Some(format!("Title {}", guid)),
        url: Some("https://example.com".to_string()),
        summary: None,
        published_at: None,
        fetched_at: Utc::now(),
        kind,
    }
}

#[test]
fn insert_items_returns_count_of_new_items() {
    let db = Db::open_in_memory().unwrap();
    let items = [
        item("a", "Feed", SourceKind::Rss),
        item("b", "Feed", SourceKind::Rss),
    ];
    assert_eq!(db.daemon().insert_items(&items, "test"), 2);
}

#[test]
fn insert_items_skips_duplicates() {
    let db = Db::open_in_memory().unwrap();
    let items = [item("a", "Feed", SourceKind::Rss)];
    assert_eq!(db.daemon().insert_items(&items, "test"), 1);
    assert_eq!(
        db.daemon().insert_items(&items, "test"),
        0,
        "duplicate must be skipped"
    );
}

// Every poll brings back items already stored: each one was written to disk again.
#[test]
fn items_already_stored_write_nothing() {
    let db = Db::open_in_memory().unwrap();
    let known = [
        item("a", "Feed", SourceKind::Rss),
        item("b", "Feed", SourceKind::Rss),
    ];
    db.daemon().insert_items(&known, "test");
    db.daemon().insert_items(&known, "test");
    db.daemon()
        .insert_items(&[item("c", "Feed", SourceKind::Rss)], "test");
    assert_eq!(db.max_item_id().unwrap(), Some(3), "ids were used up");
}

#[test]
fn unchanged_brew_metadata_writes_nothing() {
    let db = Db::open_in_memory().unwrap();
    let guid = brew_guid("formula", "uv");
    db.daemon()
        .insert_items(&[item(&guid, "Homebrew", SourceKind::Brew)], "test");
    let meta = HashMap::from([("uv".to_string(), "fast".to_string())]);
    db.daemon()
        .refresh_brew_metadata(&meta, &HashMap::new())
        .unwrap();
    assert_eq!(
        db.load_items(true).unwrap()[0].summary.as_deref(),
        Some("fast")
    );

    let before = db.conn.total_changes();
    db.daemon()
        .refresh_brew_metadata(&meta, &HashMap::new())
        .unwrap();
    assert_eq!(db.conn.total_changes(), before);
}

// Regression: once the items failed together, each was tried alone, and each waited for the
// lock again: 5 seconds an item.
#[test]
fn a_locked_database_is_waited_for_once() {
    const WAIT: Duration = Duration::from_millis(100);
    let folder = tempfile::tempdir().unwrap();
    let open = || Connection::open(folder.path().join("test.db")).unwrap();
    let db = Db { conn: open() };
    db.init_schema().unwrap();
    db.conn.busy_timeout(WAIT).unwrap();
    let items: Vec<NewItem> = (0..20)
        .map(|n| item(&format!("item-{n}"), "Feed", SourceKind::Rss))
        .collect();

    let other_program = open();
    other_program.execute_batch("BEGIN IMMEDIATE").unwrap();
    let start = Instant::now();
    assert_eq!(db.daemon().insert_items(&items, "test"), 0);
    let waited = start.elapsed();
    assert!(waited < WAIT * 5, "waited {waited:?} for {WAIT:?} at most");

    other_program.execute_batch("ROLLBACK").unwrap();
    assert_eq!(
        db.daemon().insert_items(&items, "test"),
        20,
        "the next poll"
    );
}

#[test]
fn insert_items_returns_zero_for_empty_slice() {
    let db = Db::open_in_memory().unwrap();
    assert_eq!(db.daemon().insert_items(&[], "test"), 0);
}

#[test]
fn insert_and_load() {
    let db = Db::open_in_memory().unwrap();
    assert!(
        db.daemon()
            .insert_item_if_new(&item("g1", "Feed A", SourceKind::Rss))
            .unwrap()
    );
    let items = db.load_items(true).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].guid, "g1");
    assert_eq!(items[0].source_name, "Feed A");
    assert!(!items[0].read);
}

#[test]
fn insert_deduplicates_by_guid() {
    let db = Db::open_in_memory().unwrap();
    let it = item("g1", "Feed A", SourceKind::Rss);
    assert!(db.daemon().insert_item_if_new(&it).unwrap()); // new
    assert!(!db.daemon().insert_item_if_new(&it).unwrap()); // duplicate
    assert_eq!(db.load_items(true).unwrap().len(), 1);
}

// Regression: an item without an id came back as new each time its title was corrected.
#[test]
fn an_item_known_by_its_link_is_stored_once() {
    let db = Db::open_in_memory().unwrap();
    let stored = |guid: &str, change: fn(&mut NewItem)| {
        let mut item = item(guid, "Feed", SourceKind::Rss);
        item.published_at = DateTime::from_timestamp(1_000, 0);
        item.known_by_link = true;
        change(&mut item);
        db.daemon().insert_item_if_new(&item).unwrap()
    };
    assert!(stored("a", |_| {}));
    assert!(!stored("b", |_| {}), "same link and date");
    assert!(stored("c", |item| item.source_name = "Other".into()));
    assert!(stored("d", |item| item.url = Some("https://other".into())));
    assert!(stored("e", |item| {
        item.published_at = DateTime::from_timestamp(2_000, 0);
    }));
    assert!(stored("f", |item| item.known_by_link = false));
    // Nothing tells two undated items of one page apart but their title.
    assert!(stored("g", |item| item.published_at = None));
    assert!(stored("h", |item| item.published_at = None));
}

#[test]
fn mark_read_toggles_visibility() {
    let db = Db::open_in_memory().unwrap();
    db.daemon()
        .insert_item_if_new(&item("g1", "Feed A", SourceKind::Rss))
        .unwrap();

    let unread = db.load_items(false).unwrap();
    assert_eq!(unread.len(), 1);

    db.mark_read(unread[0].id, true).unwrap();
    assert!(db.load_items(false).unwrap().is_empty());
    assert!(db.load_items(true).unwrap()[0].read);
}

#[test]
fn source_names_by_kind_separates_rss_and_brew() {
    let db = Db::open_in_memory().unwrap();
    db.daemon()
        .insert_item_if_new(&item("r1", "This Week in Rust", SourceKind::Rss))
        .unwrap();
    db.daemon()
        .insert_item_if_new(&item("r2", "Inside Rust", SourceKind::Rss))
        .unwrap();
    db.daemon()
        .insert_item_if_new(&item("b1", "Homebrew", SourceKind::Brew))
        .unwrap();
    db.daemon()
        .insert_item_if_new(&item("b2", "Homebrew", SourceKind::Brew))
        .unwrap(); // same source

    let (rss, builtins) = db.source_names_by_kind().unwrap();
    assert_eq!(
        rss,
        vec!["Inside Rust", "This Week in Rust"],
        "sorted by name"
    );
    assert_eq!(builtins, vec!["Homebrew"]);
}

#[test]
fn kind_roundtrip_through_db() {
    let db = Db::open_in_memory().unwrap();
    db.daemon()
        .insert_item_if_new(&item("b1", "Homebrew", SourceKind::Brew))
        .unwrap();
    let items = db.load_items(true).unwrap();
    assert_eq!(items[0].kind, SourceKind::Brew);
}

#[test]
fn brew_known_names_are_kept_per_kind() {
    let db = Db::open_in_memory().unwrap();
    db.daemon()
        .add_brew_known_names("formula", &["git".to_string()])
        .unwrap();
    db.daemon()
        .add_brew_known_names("cask", &["zed".to_string()])
        .unwrap();
    assert_eq!(
        db.daemon().brew_known_names("formula").unwrap(),
        BTreeSet::from(["git".to_string()])
    );
    assert_eq!(
        db.daemon().brew_known_names("cask").unwrap(),
        BTreeSet::from(["zed".to_string()])
    );
}

// A package whose insert failed must be reported by the next update, so it is not
// recorded as seen.
#[test]
fn only_brew_names_whose_item_is_stored_become_known() {
    let db = Db::open_in_memory().unwrap();
    db.daemon()
        .insert_item_if_new(&item(
            &brew_guid("formula", "uv"),
            "Homebrew",
            SourceKind::Brew,
        ))
        .unwrap();
    db.daemon()
        .add_stored_brew_names("formula", &["uv".to_string(), "mise".to_string()])
        .unwrap();
    assert_eq!(
        db.daemon().brew_known_names("formula").unwrap(),
        BTreeSet::from(["uv".to_string()])
    );
}

#[test]
fn deleting_a_feeds_items_leaves_the_other_sources() {
    let db = Db::open_in_memory().unwrap();
    for (guid, source, kind) in [
        ("1", "A", SourceKind::Rss),
        ("2", "B", SourceKind::Rss),
        ("3", "A", SourceKind::Brew),
    ] {
        db.daemon()
            .insert_item_if_new(&item(guid, source, kind))
            .unwrap();
    }
    db.delete_feed_items("A").unwrap();
    let mut left: Vec<String> = db
        .load_items(true)
        .unwrap()
        .into_iter()
        .map(|i| i.guid)
        .collect();
    left.sort();
    assert_eq!(left, ["2", "3"]);
}

#[test]
fn the_version_changes_with_every_write_and_only_then() {
    let folder = tempfile::tempdir().unwrap();
    let open = || {
        let conn = Connection::open(folder.path().join("test.db")).unwrap();
        let db = Db { conn };
        db.init_schema().unwrap();
        db
    };
    let (daemon, tui) = (open(), open());
    let start = tui.version().unwrap();
    tui.load_items(true).unwrap();
    assert_eq!(tui.version().unwrap(), start, "reading is not a change");

    daemon
        .daemon()
        .insert_items(&[item("a", "Feed", SourceKind::Rss)], "test");
    let after_the_daemon = tui.version().unwrap();
    assert_ne!(after_the_daemon, start);

    let id = tui.load_items(true).unwrap()[0].id;
    tui.mark_read(id, true).unwrap();
    assert_ne!(tui.version().unwrap(), after_the_daemon);
}

#[test]
fn an_item_without_a_title_is_read_back_without_one() {
    let db = Db::open_in_memory().unwrap();
    let titled = |guid, title: Option<&str>| NewItem {
        title: title.map(str::to_string),
        ..item(guid, "Feed", SourceKind::Rss)
    };
    // The last one as 0.6.0 stored it.
    let items = [
        titled("a", None),
        titled("b", Some("B")),
        titled("c", Some("(no title)")),
    ];
    db.daemon().insert_items(&items, "test");
    let mut stored = db.load_items(true).unwrap();
    stored.sort_by_key(|item| item.id);
    let titles: Vec<_> = stored.iter().map(|item| item.title.as_deref()).collect();
    assert_eq!(titles, [None, Some("B"), None]);
}
