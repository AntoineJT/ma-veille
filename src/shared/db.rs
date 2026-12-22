// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Context, Result};
use chrono::{TimeZone, Utc};
use directories::ProjectDirs;
use rusqlite::{Connection, params};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::shared::models::{Item, brew_guid};

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open() -> Result<Self> {
        let path = db_path().context("Could not determine data directory")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create data directory: {}", parent.display())
            })?;
        }
        let conn = Connection::open(&path)
            .with_context(|| format!("Failed to open database: {}", path.display()))?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS items (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                guid         TEXT    NOT NULL UNIQUE,
                source_name  TEXT    NOT NULL,
                title        TEXT    NOT NULL,
                url          TEXT,
                summary      TEXT,
                published_at INTEGER,
                fetched_at   INTEGER NOT NULL,
                read         INTEGER NOT NULL DEFAULT 0,
                kind         TEXT    NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_items_read
                ON items(read);
            CREATE INDEX IF NOT EXISTS idx_items_fetched_at
                ON items(fetched_at DESC);
            ",
        )?;
        Ok(())
    }

    /// Returns true if the item was inserted, false if it already existed.
    pub fn insert_item_if_new(&self, item: &Item) -> Result<bool> {
        let rows = self.conn.execute(
            "INSERT OR IGNORE INTO items
                (guid, source_name, title, url, summary, published_at, fetched_at, read, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)",
            params![
                item.guid,
                item.source_name,
                item.title,
                item.url,
                item.summary,
                item.published_at.map(|dt| dt.timestamp()),
                item.fetched_at.timestamp(),
                item.kind.as_str(),
            ],
        )?;
        Ok(rows == 1)
    }

    pub fn mark_read(&self, id: i64, read: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE items SET read = ?1 WHERE id = ?2",
            params![read as i64, id],
        )?;
        Ok(())
    }

    /// Every item, newest first; only the unread ones unless `show_read`. Filtering by
    /// source happens in memory (`App::filtered_items`), so the sidebar counts stay
    /// right for every source at once.
    pub fn load_items(&self, show_read: bool) -> Result<Vec<Item>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, guid, source_name, title, url, summary, published_at, fetched_at, read, kind
             FROM items WHERE ?1 OR read = 0 ORDER BY fetched_at DESC",
        )?;

        let map_row = |row: &rusqlite::Row| -> rusqlite::Result<Item> {
            let published_ts: Option<i64> = row.get(6)?;
            let fetched_ts: i64 = row.get(7)?;
            let read: i64 = row.get(8)?;
            let kind_str: String = row.get(9)?;
            Ok(Item {
                id: row.get(0)?,
                guid: row.get(1)?,
                source_name: row.get(2)?,
                title: row.get(3)?,
                url: row.get(4)?,
                summary: row.get(5)?,
                published_at: published_ts.and_then(|ts| Utc.timestamp_opt(ts, 0).single()),
                fetched_at: Utc
                    .timestamp_opt(fetched_ts, 0)
                    .single()
                    .unwrap_or_else(Utc::now),
                read: read != 0,
                kind: kind_str.parse().unwrap(),
            })
        };

        let items = stmt
            .query_map(params![show_read], map_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(items)
    }

    /// Returns (rss_sources, builtin_sources) — each sorted alphabetically.
    pub fn source_names_by_kind(&self) -> Result<(Vec<String>, Vec<String>)> {
        let rss = {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT source_name FROM items WHERE kind = 'rss' ORDER BY source_name",
            )?;
            stmt.query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?
        };
        let builtins = {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT source_name FROM items WHERE kind != 'rss' ORDER BY source_name",
            )?;
            stmt.query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?
        };
        Ok((rss, builtins))
    }

    /// The newest item id stored, read or not.
    pub fn max_item_id(&self) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT MAX(id) FROM items", [], |row| row.get(0))?)
    }

    /// Unread and total item counts per source, over every item whatever the TUI loads:
    /// with read items hidden, the loaded list alone would make both counts equal.
    pub fn source_counts(&self) -> Result<HashMap<String, (usize, usize)>> {
        let mut stmt = self.conn.prepare(
            "SELECT source_name, SUM(read = 0), COUNT(*) FROM items GROUP BY source_name",
        )?;
        let counts = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    (
                        row.get::<_, i64>(1)? as usize,
                        row.get::<_, i64>(2)? as usize,
                    ),
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(counts)
    }

    /// Refresh the summary of all brew items already in the DB.
    /// Runs in a single transaction — versions and descriptions change on every
    /// `brew update`, not just for newly added packages.
    /// Inserts the items not stored yet and returns how many were. A failed insert is
    /// logged under `[tag]` and skipped: one bad item must not drop the rest of a poll
    /// or a `brew update`.
    pub fn insert_items(&self, items: &[Item], tag: &str) -> usize {
        let mut inserted = 0;
        for item in items {
            match self.insert_item_if_new(item) {
                Ok(true) => inserted += 1,
                Ok(false) => {}
                Err(e) => eprintln!("[{tag}] DB error for {}: {e}", item.guid),
            }
        }
        inserted
    }

    pub fn refresh_brew_metadata(
        &self,
        formula_meta: &HashMap<String, String>,
        cask_meta: &HashMap<String, String>,
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (subkind, meta) in [("formula", formula_meta), ("cask", cask_meta)] {
            for (name, summary) in meta {
                tx.execute(
                    "UPDATE items SET summary = ?1 WHERE guid = ?2",
                    params![summary, brew_guid(subkind, name)],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

pub fn db_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "ma-veille").map(|dirs| dirs.data_local_dir().join("ma-veille.db"))
}

impl Db {
    /// A fresh, empty database that lives only as long as the returned `Db`.
    /// Used by tests, including the TUI binary's, which cannot see `cfg(test)` items of the lib.
    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    /// Makes every later write fail, as a locked or read-only database would. Used by
    /// tests of the error paths, including the TUI binary's.
    #[doc(hidden)]
    pub fn refuse_writes(&self) -> anyhow::Result<()> {
        self.conn.execute_batch("PRAGMA query_only = ON")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::models::{Item, SourceKind};
    use chrono::Utc;

    fn item(guid: &str, source: &str, kind: SourceKind) -> Item {
        Item {
            id: 0,
            guid: guid.to_string(),
            source_name: source.to_string(),
            title: format!("Title {}", guid),
            url: Some("https://example.com".to_string()),
            summary: None,
            published_at: None,
            fetched_at: Utc::now(),
            read: false,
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
        assert_eq!(db.insert_items(&items, "test"), 2);
    }

    #[test]
    fn insert_items_skips_duplicates() {
        let db = Db::open_in_memory().unwrap();
        let items = [item("a", "Feed", SourceKind::Rss)];
        assert_eq!(db.insert_items(&items, "test"), 1);
        assert_eq!(
            db.insert_items(&items, "test"),
            0,
            "duplicate must be skipped"
        );
    }

    #[test]
    fn insert_items_returns_zero_for_empty_slice() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.insert_items(&[], "test"), 0);
    }

    #[test]
    fn insert_and_load() {
        let db = Db::open_in_memory().unwrap();
        assert!(
            db.insert_item_if_new(&item("g1", "Feed A", SourceKind::Rss))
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
        assert!(db.insert_item_if_new(&it).unwrap()); // new
        assert!(!db.insert_item_if_new(&it).unwrap()); // duplicate
        assert_eq!(db.load_items(true).unwrap().len(), 1);
    }

    #[test]
    fn mark_read_toggles_visibility() {
        let db = Db::open_in_memory().unwrap();
        db.insert_item_if_new(&item("g1", "Feed A", SourceKind::Rss))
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
        db.insert_item_if_new(&item("r1", "This Week in Rust", SourceKind::Rss))
            .unwrap();
        db.insert_item_if_new(&item("b1", "Homebrew", SourceKind::Brew))
            .unwrap();
        db.insert_item_if_new(&item("b2", "Homebrew", SourceKind::Brew))
            .unwrap(); // same source

        let (rss, builtins) = db.source_names_by_kind().unwrap();
        assert_eq!(rss, vec!["This Week in Rust"]);
        assert_eq!(builtins, vec!["Homebrew"]);
    }

    #[test]
    fn kind_roundtrip_through_db() {
        let db = Db::open_in_memory().unwrap();
        db.insert_item_if_new(&item("b1", "Homebrew", SourceKind::Brew))
            .unwrap();
        let items = db.load_items(true).unwrap();
        assert_eq!(items[0].kind, SourceKind::Brew);
    }
}
