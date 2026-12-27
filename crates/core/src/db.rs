// SPDX-License-Identifier: GPL-3.0-or-later

use chrono::{TimeZone, Utc};
use directories::ProjectDirs;
use rusqlite::{Connection, Result, params};
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::PathBuf;

use crate::models::{Item, NewItem, brew_guid};

/// Why the database cannot be used at all. Once open, its errors are SQLite's own.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("no folder for the database")]
    NoFolder,
    #[error("cannot create the folder {0}")]
    Folder(PathBuf, #[source] io::Error),
    #[error("cannot open the database {0}")]
    Database(PathBuf, #[source] rusqlite::Error),
}

/// The database, as a user interface has it: everything to read, and only what the user
/// decides to write. What fills it is apart, in [`DaemonDb`].
pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open() -> Result<Self, OpenError> {
        let path = db_path().ok_or(OpenError::NoFolder)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| OpenError::Folder(parent.into(), e))?;
        }
        Connection::open(&path)
            .and_then(Self::with_schema)
            .map_err(|e| OpenError::Database(path, e))
    }

    fn with_schema(conn: Connection) -> Result<Self> {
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
            CREATE INDEX IF NOT EXISTS idx_items_fetched_at
                ON items(fetched_at DESC);
            -- Homebrew package names already seen, per kind ('formula' or 'cask'):
            -- the baseline new packages are detected against.
            CREATE TABLE IF NOT EXISTS brew_known_names (
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                PRIMARY KEY (kind, name)
            ) WITHOUT ROWID;
            ",
        )?;
        Ok(())
    }

    /// The writes of the daemon. A user interface has no business there: clippy refuses
    /// this call in its crate (`crates/tui/clippy.toml`).
    pub fn daemon(&self) -> DaemonDb<'_> {
        DaemonDb(self)
    }

    pub fn mark_read(&self, id: i64, read: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE items SET read = ?1 WHERE id = ?2",
            params![read as i64, id],
        )?;
        Ok(())
    }

    /// Deletes every item of the feed `name`, read or not, for good. Never those of a
    /// built-in source, which a feed added by hand to config.toml may be named after.
    pub fn delete_feed_items(&self, name: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM items WHERE kind = 'rss' AND source_name = ?1",
            params![name],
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

        let map_row = |row: &rusqlite::Row| -> Result<Item> {
            let published_ts: Option<i64> = row.get(6)?;
            let fetched_ts: i64 = row.get(7)?;
            let read: i64 = row.get(8)?;
            let kind_str: String = row.get(9)?;
            Ok(Item {
                id: row.get(0)?,
                guid: row.get(1)?,
                source_name: row.get(2)?,
                title: stored_title(row.get(3)?),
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
            .collect::<Result<Vec<_>>>()?;

        Ok(items)
    }

    /// Returns (rss_sources, builtin_sources) — each sorted alphabetically.
    pub fn source_names_by_kind(&self) -> Result<(Vec<String>, Vec<String>)> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT source_name, (kind = 'rss') AS is_rss FROM items ORDER BY source_name",
        )?;
        let (mut rss, mut builtins) = (Vec::new(), Vec::new());
        for source in stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))? {
            let (name, is_rss) = source?;
            if is_rss {
                rss.push(name);
            } else {
                builtins.push(name);
            }
        }
        Ok((rss, builtins))
    }

    /// Differs from the last one once anything was written, by this program or another.
    pub fn version(&self) -> Result<(i64, u64)> {
        // SQLite counts the writes of the other connections in one, this one's in the other.
        let others = self
            .conn
            .pragma_query_value(None, "data_version", |row| row.get(0))?;
        Ok((others, self.conn.total_changes()))
    }

    /// The newest item id stored, read or not.
    pub fn max_item_id(&self) -> Result<Option<i64>> {
        self.conn
            .query_row("SELECT MAX(id) FROM items", [], |row| row.get(0))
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
            .collect::<Result<_>>()?;
        Ok(counts)
    }
}

/// What the daemon alone writes, and reads to do so, reached with [`Db::daemon`].
pub struct DaemonDb<'a>(&'a Db);

impl DaemonDb<'_> {
    /// Returns true if the item was inserted, false if it already existed.
    pub fn insert_item_if_new(&self, item: &NewItem) -> Result<bool> {
        let mut insert = self.0.conn.prepare_cached(
            // Not left to OR IGNORE alone: it uses up an id, so it writes, for each item
            // already stored.
            "INSERT OR IGNORE INTO items
                (guid, source_name, title, url, summary, published_at, fetched_at, read, kind)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8
             WHERE NOT EXISTS (SELECT 1 FROM items WHERE guid = ?1)
             AND NOT EXISTS (SELECT 1 FROM items WHERE ?9 AND source_name = ?2
                             AND url = ?4 AND published_at = ?6)",
        )?;
        let rows = insert.execute(params![
            item.guid,
            item.source_name,
            item.title.as_deref().unwrap_or_default(),
            item.url,
            item.summary,
            item.published_at.map(|dt| dt.timestamp()),
            item.fetched_at.timestamp(),
            item.kind.as_str(),
            item.known_by_link,
        ])?;
        Ok(rows == 1)
    }

    /// Inserts the items not stored yet and returns how many were. An error, logged under
    /// `[tag]`, stores none of them: a locked database or a full disk refuses them all, and
    /// the next poll or `brew update` brings them back.
    pub fn insert_items(&self, items: &[NewItem], tag: &str) -> usize {
        self.insert_together(items).unwrap_or_else(|e| {
            eprintln!(
                "[{tag}] DB error, {} item(s) not stored: {e:#}",
                items.len()
            );
            0
        })
    }

    /// In one transaction: written to disk once, rather than once per item.
    fn insert_together(&self, items: &[NewItem]) -> Result<usize> {
        let tx = self.0.conn.unchecked_transaction()?;
        let mut inserted = 0;
        for item in items {
            inserted += usize::from(self.insert_item_if_new(item)?);
        }
        tx.commit()?;
        Ok(inserted)
    }

    /// Refresh the summary of all brew items already in the DB.
    /// Runs in a single transaction — versions and descriptions change on every
    /// `brew update`, not just for newly added packages.
    pub fn refresh_brew_metadata(
        &self,
        formula_meta: &HashMap<String, String>,
        cask_meta: &HashMap<String, String>,
    ) -> Result<()> {
        let tx = self.0.conn.unchecked_transaction()?;
        for (subkind, meta) in [("formula", formula_meta), ("cask", cask_meta)] {
            for (name, summary) in meta {
                tx.execute(
                    "UPDATE items SET summary = ?1 WHERE guid = ?2 AND summary IS NOT ?1",
                    params![summary, brew_guid(subkind, name)],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Homebrew package names of `kind` already seen.
    pub fn brew_known_names(&self, kind: &str) -> Result<BTreeSet<String>> {
        let mut stmt = self
            .0
            .conn
            .prepare("SELECT name FROM brew_known_names WHERE kind = ?1")?;
        let names = stmt
            .query_map(params![kind], |row| row.get(0))?
            .collect::<Result<_>>()?;
        Ok(names)
    }

    /// Adds `names` to the names of `kind` already seen.
    pub fn add_brew_known_names<'a>(
        &self,
        kind: &str,
        names: impl IntoIterator<Item = &'a String>,
    ) -> Result<()> {
        let tx = self.0.conn.unchecked_transaction()?;
        {
            let mut stmt =
                tx.prepare("INSERT OR IGNORE INTO brew_known_names (kind, name) VALUES (?1, ?2)")?;
            for name in names {
                stmt.execute(params![kind, name])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Adds to the names of `kind` already seen those of `names` whose item is stored: one
    /// whose insert failed stays unseen, so the next `brew update` reports it.
    pub fn add_stored_brew_names(&self, kind: &str, names: &[String]) -> Result<()> {
        let tx = self.0.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO brew_known_names (kind, name)
                 SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM items WHERE guid = ?3)",
            )?;
            for name in names {
                stmt.execute(params![kind, name, brew_guid(kind, name)])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

/// The column takes no NULL: an item without a title has an empty one, or this text when
/// 0.6.0 or an older version stored it.
fn stored_title(title: String) -> Option<String> {
    Some(title).filter(|title| !title.is_empty() && title != "(no title)")
}

pub fn db_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "ma-veille").map(|dirs| dirs.data_local_dir().join("ma-veille.db"))
}

impl Db {
    /// A fresh, empty database that lives only as long as the returned `Db`.
    /// Used by tests, including the TUI binary's, which cannot see `cfg(test)` items of the lib.
    pub fn open_in_memory() -> Result<Self> {
        Self::with_schema(Connection::open_in_memory()?)
    }

    /// Makes every later write fail, as a locked or read-only database would. Used by
    /// tests of the error paths, including the TUI binary's.
    #[doc(hidden)]
    pub fn refuse_writes(&self) -> Result<()> {
        self.conn.execute_batch("PRAGMA query_only = ON")?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "db_tests.rs"]
mod tests;
