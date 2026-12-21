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
use feed_rs::model::FeedType;

fn feed_item_to_item(entry: &feed_rs::model::Entry, feed_type: &FeedType, feed_name: &str) -> Item {
    // feed-rs says text/plain for what is plain text in Atom (`type="text"`) and JSON
    // Feed (`summary`, `content_text`), but also for every RSS 1.0 description, which
    // holds HTML in practice: only the first two are escaped.
    let typed = matches!(feed_type, FeedType::Atom | FeedType::JSON);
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
        .map(|s| {
            as_html(
                &s.content,
                typed && s.content_type.ty() == "text" && s.content_type.subty() == "plain",
            )
        })
        .or_else(|| {
            let c = entry.content.as_ref()?;
            let plain = typed && c.content_type.ty() == "text" && c.content_type.subty() == "plain";
            Some(as_html(c.body.as_deref()?, plain))
        });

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

/// Summaries are stored and shown as HTML. A plain-text one (Atom `type="text"`, the
/// default there, or JSON Feed `summary` and `content_text`) is escaped and its line breaks kept, so
/// it reads as written rather than as a single line with its `<…>` taken for tags.
fn as_html(text: &str, plain: bool) -> String {
    if !plain {
        return text.to_string();
    }
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br>")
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
        .map(|e| feed_item_to_item(e, &feed_data.feed_type, &feed.name))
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

/// The feeds of `current` whose URL is not in `known`, which then records them: each
/// feed is reported new once, on the first iteration that sees it.
fn take_new_feeds(current: &[FeedConfig], known: &mut HashSet<String>) -> Vec<FeedConfig> {
    let new: Vec<FeedConfig> = current
        .iter()
        .filter(|f| !known.contains(&f.url))
        .cloned()
        .collect();
    known.extend(new.iter().map(|f| f.url.clone()));
    new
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
        let newly_added = take_new_feeds(&current_feeds, &mut known_urls);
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

    // ── newly-added feed detection ────────────────────────────────────────────
    // Through take_new_feeds, the function the poller calls: a test that filtered its
    // own copy would pass whatever the poller does.

    fn feed(name: &str, url: &str) -> FeedConfig {
        FeedConfig {
            name: name.into(),
            url: url.into(),
            enabled: true,
        }
    }

    #[test]
    fn take_new_feeds_returns_only_unknown_urls() {
        let mut known: HashSet<String> = ["https://a.com/rss".to_string()].into_iter().collect();
        let current = [
            feed("A", "https://a.com/rss"),
            feed("B", "https://b.com/rss"),
        ];
        let new = take_new_feeds(&current, &mut known);
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].url, "https://b.com/rss");
    }

    #[test]
    fn take_new_feeds_reports_a_feed_once() {
        let mut known = HashSet::new();
        let current = [feed("A", "https://a.com/rss")];
        assert_eq!(take_new_feeds(&current, &mut known).len(), 1);
        assert!(
            take_new_feeds(&current, &mut known).is_empty(),
            "a feed seen once must not be polled as new again"
        );
    }

    #[test]
    fn take_new_feeds_is_empty_when_all_known() {
        let current = [
            feed("A", "https://a.com/rss"),
            feed("B", "https://b.com/rss"),
        ];
        let mut known: HashSet<String> = current.iter().map(|f| f.url.clone()).collect();
        assert!(take_new_feeds(&current, &mut known).is_empty());
    }

    fn entries(feed: &str) -> Vec<Item> {
        let parsed = feed_rs::parser::parse(feed.as_bytes()).unwrap();
        parsed
            .entries
            .iter()
            .map(|e| feed_item_to_item(e, &parsed.feed_type, "F"))
            .collect()
    }

    // Regression: summaries are shown as HTML since 0.3.0, so a plain-text summary
    // (Atom type="text", the default) lost its line breaks, and text that looks like
    // a tag (`Vec<T>`) vanished.
    #[test]
    fn plain_text_summary_is_stored_as_html_that_shows_it_as_written() {
        let items = entries(
            r#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom"><title>F</title><id>f</id><updated>2026-12-01T00:00:00Z</updated>
            <entry><id>e1</id><title>t</title><updated>2026-12-01T00:00:00Z</updated>
            <summary type="text">Changes:
- Vec&lt;T&gt; &amp; co
- fix B</summary></entry>
            <entry><id>e2</id><title>t</title><updated>2026-12-01T00:00:00Z</updated>
            <summary type="html">&lt;p&gt;kept &lt;b&gt;as&lt;/b&gt; html&lt;/p&gt;</summary></entry></feed>"#,
        );
        assert_eq!(
            items[0].summary.as_deref(),
            Some("Changes:<br>- Vec&lt;T&gt; &amp; co<br>- fix B")
        );
        assert_eq!(
            items[1].summary.as_deref(),
            Some("<p>kept <b>as</b> html</p>")
        );
    }

    // Regression: feed-rs types every RSS 1.0 <description> as text/plain, though
    // these feeds put HTML there; escaping it showed the tags as text.
    #[test]
    fn rss1_description_is_kept_as_html() {
        let items = entries(
            r#"<?xml version="1.0"?><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/">
            <channel rdf:about="f"><title>F</title><link>https://f</link><description>d</description></channel>
            <item rdf:about="https://f/1"><title>t</title><link>https://f/1</link>
            <description>&lt;p&gt;Hello &lt;b&gt;world&lt;/b&gt;&lt;/p&gt;</description></item></rdf:RDF>"#,
        );
        assert_eq!(
            items[0].summary.as_deref(),
            Some("<p>Hello <b>world</b></p>")
        );
    }
}
