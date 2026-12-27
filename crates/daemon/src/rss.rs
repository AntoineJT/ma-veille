// SPDX-License-Identifier: GPL-3.0-or-later

//! Reads the feeds. "RSS" here means any of three formats, which feed-rs recognizes and turns
//! into one structure: RSS and Atom, both XML, and JSON Feed. Atom and JSON Feed say whether a
//! text is plain or HTML; RSS does not.

use anyhow::{Result, bail};
use chrono::Utc;
use feed_rs::parser;
use reqwest::{Client, Response, Url};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::watch;

use feed_rs::model::{FeedType, Link};
use ma_veille_core::config::{Config, FeedConfig};
use ma_veille_core::db::Db;
use ma_veille_core::models::{NewItem, SourceKind};

/// The largest feed read. Those that keep every article since their first weigh a few MB.
const MAX_FEED_BYTES: usize = 20_000_000;

fn feed_item_to_item(
    entry: &feed_rs::model::Entry,
    feed_type: &FeedType,
    address: &Url,
    feed_name: &str,
) -> NewItem {
    // feed-rs says text/plain for what is plain text in Atom (`type="text"`) and JSON
    // Feed (`summary`, `content_text`), but also for every RSS 1.0 description, which
    // holds HTML in practice: only the first two are escaped.
    let says_text_kind = matches!(feed_type, FeedType::Atom | FeedType::JSON);
    let is_plain = |kind: &str| says_text_kind && kind.starts_with("text/plain");
    let now = Utc::now();
    let title = entry
        .title
        .as_ref()
        .map(|t| {
            let line = t.content.split_whitespace().collect::<Vec<_>>().join(" ");
            as_html(&line, is_plain(t.content_type.as_str()))
        })
        .unwrap_or_else(|| "(no title)".to_string());

    // Only Atom says what a link is for: "alternate" is the page of the item.
    let is_page = |link: &&Link| matches!(link.rel.as_deref(), None | Some("alternate"));
    let page = entry.links.iter().find(is_page).or(entry.links.first());
    let url = page.map(|link| match address.join(&link.href) {
        Ok(url) => url.into(),
        Err(_) => link.href.clone(),
    });

    let summary = entry.summary.as_ref();
    let content = entry.content.as_ref();
    let described = entry.media.iter().find_map(|m| m.description.as_ref());
    let text = summary
        .map(|s| (s.content.as_str(), &s.content_type))
        .or_else(|| content.and_then(|c| Some((c.body.as_deref()?, &c.content_type))))
        // Where YouTube describes its videos.
        .or_else(|| described.map(|d| (d.content.as_str(), &d.content_type)));
    let summary = text.map(|(text, kind)| as_html(text, is_plain(kind.as_str())));

    let published_at = entry
        .published
        .or(entry.updated)
        .map(|dt| dt.with_timezone(&Utc));

    let guid = if !entry.id.is_empty() {
        entry.id.clone()
    } else if entry.links.is_empty() {
        // Neither id nor link: what the item says is all there is to know it by.
        let title = entry.title.as_ref().map(|t| &t.content);
        format!("{feed_name}\n{title:?}\n{:?}", text.map(|(text, _)| text))
    } else {
        parser::generate_id(&entry.links, &entry.title, None)
    };

    NewItem {
        guid,
        known_by_link: entry.id.is_empty() && !entry.links.is_empty(),
        source_name: feed_name.to_string(),
        title,
        url,
        summary,
        published_at,
        fetched_at: now,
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

pub async fn poll_once(feed: &FeedConfig, client: &Client) -> Result<Vec<NewItem>> {
    let (bytes, address) = download(&feed.url, client).await?;
    parse(&bytes, &address, &feed.name)
}

/// The items of the feed in `bytes`, found at `address`.
pub fn parse(bytes: &[u8], address: &Url, feed_name: &str) -> Result<Vec<NewItem>> {
    // The relative links are completed later, not by feed-rs: it leaves those of JSON Feed as
    // they are, and would make another id for the items that have only such a link.
    let feed = parser::Builder::new()
        // It would hide that an item has no id: `feed_item_to_item` makes one.
        .id_generator(|_, _, _| String::new())
        .build()
        .parse(bytes)?;
    // A link such as "#" would take the parameters, where a private feed has its token.
    let mut address = address.clone();
    address.set_query(None);
    let to_item = |entry| feed_item_to_item(entry, &feed.feed_type, &address, feed_name);
    let mut items: Vec<_> = feed.entries.iter().map(to_item).collect();
    // The items of one page, such as a changelog, are told apart by their titles.
    let mut uses = HashMap::new();
    for item in &items {
        *uses.entry(item.url.clone()).or_insert(0) += 1;
    }
    for item in &mut items {
        item.known_by_link &= uses.get(&item.url) == Some(&1);
    }
    Ok(items)
}

/// A feed and the address it was found at, redirects followed. The errors never hold the
/// address: that of a private feed has its token, and they go to the log.
async fn download(url: &str, client: &Client) -> Result<(Vec<u8>, Url)> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .and_then(Response::error_for_status)
        .map_err(reqwest::Error::without_url)?;
    let address = response.url().clone();
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        if body.len() + chunk.len() > MAX_FEED_BYTES {
            bail!("larger than {} MB", MAX_FEED_BYTES / 1_000_000);
        }
        body.extend_from_slice(&chunk);
    }
    Ok((body, address))
}

/// Fetch all feeds concurrently and return all items.
/// Does NOT touch the DB — callers insert synchronously so no &Db crosses an await.
async fn fetch_all(feeds: &[FeedConfig], client: &Client) -> Vec<NewItem> {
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
            Ok(Err(e)) => eprintln!("[rss] Fetch error for {name:?}: {e:#}"),
            Err(e) => eprintln!("[rss] Task error for {name:?}: {e}"),
        }
    }
    items
}

/// More than an editor takes to save config.toml.
const SAVE_TIME: Duration = Duration::from_secs(1);

/// Run the RSS polling loop.
/// `feeds` comes from the config watcher: a change is polled immediately.
pub async fn run_rss_task(
    db: Db,
    interval_secs: u64,
    mut feeds: watch::Receiver<Vec<FeedConfig>>,
) -> Result<()> {
    let client = Client::builder()
        .user_agent(concat!("ma-veille/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let interval = Duration::from_secs(interval_secs);
    loop {
        let current_feeds = feeds.borrow_and_update().clone();

        // Every feed, those just added to config.toml included: a change
        // ends the sleep below, so a new feed is polled at once.
        let mut items = fetch_all(&current_feeds, &client).await;
        // A feed may have been removed meanwhile, and its items deleted: they must not come
        // back. Asked of the file, as the config watcher may not have seen the change yet.
        let mut config = Config::load();
        if config.as_ref().is_ok_and(|config| config.feeds.is_empty()) {
            // Either the last feed was removed, or an editor has emptied the file to save it.
            tokio::time::sleep(SAVE_TIME).await;
            config = Config::load();
        }
        if let Ok(config) = config {
            items.retain(|item| config.feeds.iter().any(|f| f.name == item.source_name));
        }
        let n = db.daemon().insert_items(&items, "rss");
        if n > 0 {
            eprintln!("[rss] {} new item(s)", n);
        }

        // Sleep until next interval or until config watcher wakes us early
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            // Without a config watcher, only the interval counts.
            Ok(()) = feeds.changed() => {
                eprintln!("[rss] Config changed — will pick up new feeds on next iteration");
            }
        }
    }
}

#[cfg(test)]
#[path = "rss_tests.rs"]
mod tests;
