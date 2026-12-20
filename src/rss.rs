// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use chrono::Utc;
use feed_rs::parser;
use reqwest::Client;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

use crate::config::FeedConfig;
use crate::db::Db;
use crate::models::{Item, SourceKind};

fn feed_item_to_item(entry: &feed_rs::model::Entry, feed_name: &str) -> Item {
    let now = Utc::now();
    let title = entry
        .title
        .as_ref()
        .map(|t| t.content.clone())
        .unwrap_or_else(|| "(no title)".to_string());

    let url = entry.links.first().map(|l| l.href.clone());

    let summary = entry
        .summary
        .as_ref()
        .map(|s| s.content.clone())
        .or_else(|| entry.content.as_ref().and_then(|c| c.body.clone()));

    let published_at = entry
        .published
        .or(entry.updated)
        .map(|dt| dt.with_timezone(&Utc));

    Item {
        id: 0,
        guid: entry.id.clone(),
        source_name: feed_name.to_string(),
        title,
        url,
        summary,
        published_at,
        fetched_at: now,
        read: false,
        kind: SourceKind::Rss,
    }
}

pub async fn poll_once(feed: &FeedConfig, client: &Client) -> Result<Vec<Item>> {
    let bytes = client
        .get(&feed.url)
        .timeout(Duration::from_secs(15))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;

    let feed_data = parser::parse(bytes.as_ref())?;
    let items = feed_data
        .entries
        .iter()
        .map(|e| feed_item_to_item(e, &feed.name))
        .collect();

    Ok(items)
}

/// Fetch all feeds concurrently and return all items.
/// Does NOT touch the DB — callers insert synchronously so no &Db crosses an await.
async fn fetch_all(feeds: &[FeedConfig], client: &Client) -> Vec<Item> {
    let handles: Vec<_> = feeds
        .iter()
        .map(|f| {
            let f = f.clone();
            let c = client.clone();
            let name = f.name.clone();
            (name, tokio::spawn(async move { poll_once(&f, &c).await }))
        })
        .collect();

    let mut items = Vec::new();
    for (name, handle) in handles {
        match handle.await {
            Ok(Ok(batch)) => items.extend(batch),
            Ok(Err(e)) => eprintln!("[rss] Fetch error for {name:?}: {e}"),
            Err(e) => eprintln!("[rss] Task error for {name:?}: {e}"),
        }
    }
    items
}

/// Insert items into the DB (sync) and return the count of newly inserted ones.
fn insert_items(items: &[Item], db: &Db) -> usize {
    let mut inserted = 0;
    for item in items {
        match db.insert_item_if_new(item) {
            Ok(true) => inserted += 1,
            Ok(false) => {}
            Err(e) => eprintln!("[rss] DB error: {}", e),
        }
    }
    inserted
}

/// Run the RSS polling loop.
/// `feeds` is shared with the config watcher — updated when config.toml changes.
/// `notify` is signalled by the config watcher so new feeds are polled immediately.
pub async fn run_rss_task(
    db: Db,
    interval_secs: u64,
    feeds: Arc<Mutex<Vec<FeedConfig>>>,
    notify: Arc<Notify>,
) -> Result<()> {
    let client = Client::builder()
        .user_agent(concat!("ma-veille/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let interval = Duration::from_secs(interval_secs);
    let mut known_urls: HashSet<String> = feeds
        .lock()
        .unwrap()
        .iter()
        .map(|f| f.url.clone())
        .collect();

    loop {
        let current_feeds = feeds.lock().unwrap().clone();

        // Detect and immediately poll any newly added feeds
        let newly_added: Vec<FeedConfig> = current_feeds
            .iter()
            .filter(|f| !known_urls.contains(&f.url))
            .cloned()
            .collect();
        if !newly_added.is_empty() {
            eprintln!(
                "[rss] {} new feed(s) — polling immediately",
                newly_added.len()
            );
            // fetch_all is async but holds no &Db — safe across await
            let items = fetch_all(&newly_added, &client).await;
            let n = insert_items(&items, &db);
            if n > 0 {
                eprintln!("[rss] {} new item(s) from new feed(s)", n);
            }
            for f in &newly_added {
                known_urls.insert(f.url.clone());
            }
        }

        // Regular poll of all feeds
        let items = fetch_all(&current_feeds, &client).await;
        let n = insert_items(&items, &db);
        if n > 0 {
            eprintln!("[rss] {} new item(s)", n);
        }

        // Sleep until next interval or until config watcher wakes us early
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = notify.notified() => {
                eprintln!("[rss] Config changed — will pick up new feeds on next iteration");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::models::SourceKind;
    use chrono::Utc;

    fn make_item(guid: &str, source: &str) -> Item {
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
            kind: SourceKind::Rss,
        }
    }

    // ── insert_items ──────────────────────────────────────────────────────────

    #[test]
    fn insert_items_returns_count_of_new_items() {
        let db = Db::open_in_memory().unwrap();
        let items = vec![make_item("a", "Feed"), make_item("b", "Feed")];
        let n = insert_items(&items, &db);
        assert_eq!(n, 2);
    }

    #[test]
    fn insert_items_skips_duplicates() {
        let db = Db::open_in_memory().unwrap();
        let items = vec![make_item("a", "Feed")];
        let first = insert_items(&items, &db);
        let second = insert_items(&items, &db);
        assert_eq!(first, 1);
        assert_eq!(second, 0, "duplicate must be skipped");
    }

    #[test]
    fn insert_items_returns_zero_for_empty_slice() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(insert_items(&[], &db), 0);
    }

    // ── newly-added feed detection (known_urls logic) ─────────────────────────

    #[test]
    fn known_urls_detects_newly_added_feed() {
        // Mirrors the filter used in run_rss_task to find new feeds
        let known: std::collections::HashSet<String> =
            ["https://a.com/rss".to_string()].into_iter().collect();

        let current = vec![
            FeedConfig {
                name: "A".into(),
                url: "https://a.com/rss".into(),
                enabled: true,
            },
            FeedConfig {
                name: "B".into(),
                url: "https://b.com/rss".into(),
                enabled: true,
            },
        ];

        let newly_added: Vec<&FeedConfig> =
            current.iter().filter(|f| !known.contains(&f.url)).collect();

        assert_eq!(newly_added.len(), 1);
        assert_eq!(newly_added[0].url, "https://b.com/rss");
    }

    #[test]
    fn known_urls_no_new_feeds_when_all_known() {
        let known: std::collections::HashSet<String> = [
            "https://a.com/rss".to_string(),
            "https://b.com/rss".to_string(),
        ]
        .into_iter()
        .collect();

        let current = vec![
            FeedConfig {
                name: "A".into(),
                url: "https://a.com/rss".into(),
                enabled: true,
            },
            FeedConfig {
                name: "B".into(),
                url: "https://b.com/rss".into(),
                enabled: true,
            },
        ];

        let newly_added: Vec<&FeedConfig> =
            current.iter().filter(|f| !known.contains(&f.url)).collect();

        assert!(newly_added.is_empty());
    }
}
