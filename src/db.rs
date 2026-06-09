use anyhow::{Context, Result};
use chrono::{TimeZone, Utc};
use directories::ProjectDirs;
use rusqlite::{Connection, params};
use std::path::PathBuf;

use crate::models::Item;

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

    pub fn load_items(&self, show_read: bool, source_filter: Option<&str>) -> Result<Vec<Item>> {
        let mut stmt = match (show_read, source_filter) {
            (true, None) => self.conn.prepare(
                "SELECT id, guid, source_name, title, url, summary, published_at, fetched_at, read, kind
                 FROM items ORDER BY fetched_at DESC",
            )?,
            (false, None) => self.conn.prepare(
                "SELECT id, guid, source_name, title, url, summary, published_at, fetched_at, read, kind
                 FROM items WHERE read = 0 ORDER BY fetched_at DESC",
            )?,
            (true, Some(_)) => self.conn.prepare(
                "SELECT id, guid, source_name, title, url, summary, published_at, fetched_at, read, kind
                 FROM items WHERE source_name = ?1 ORDER BY fetched_at DESC",
            )?,
            (false, Some(_)) => self.conn.prepare(
                "SELECT id, guid, source_name, title, url, summary, published_at, fetched_at, read, kind
                 FROM items WHERE source_name = ?1 AND read = 0 ORDER BY fetched_at DESC",
            )?,
        };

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

        let items = if let Some(src) = source_filter {
            stmt.query_map(params![src], map_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            stmt.query_map([], map_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };

        Ok(items)
    }

    pub fn source_names(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT source_name FROM items ORDER BY source_name")?;
        let names = stmt
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(names)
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

    pub fn unread_count(&self, source_filter: Option<&str>) -> Result<i64> {
        match source_filter {
            None => {
                let count: i64 =
                    self.conn
                        .query_row("SELECT COUNT(*) FROM items WHERE read = 0", [], |r| {
                            r.get(0)
                        })?;
                Ok(count)
            }
            Some(src) => {
                let count: i64 = self.conn.query_row(
                    "SELECT COUNT(*) FROM items WHERE read = 0 AND source_name = ?1",
                    params![src],
                    |r| r.get(0),
                )?;
                Ok(count)
            }
        }
    }
}

pub fn db_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "ma-veille").map(|dirs| dirs.data_local_dir().join("ma-veille.db"))
}
