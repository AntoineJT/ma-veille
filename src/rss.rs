use anyhow::Result;
use chrono::Utc;
use feed_rs::parser;
use reqwest::Client;
use std::time::Duration;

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
        .or_else(|| {
            entry
                .content
                .as_ref()
                .and_then(|c| c.body.clone())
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

pub async fn poll_once(feed: &FeedConfig, client: &Client) -> Result<Vec<Item>> {
    let bytes = client
        .get(&feed.url)
        .timeout(Duration::from_secs(15))
        .send()
        .await?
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

pub async fn run_rss_task(feeds: Vec<FeedConfig>, db: Db, interval_secs: u64) -> Result<()> {
    let client = Client::builder()
        .user_agent("ma-veille/0.1")
        .build()?;

    let interval = Duration::from_secs(interval_secs);

    loop {
        let mut handles = Vec::new();
        for feed in &feeds {
            let feed_clone = feed.clone();
            let client_clone = client.clone();
            handles.push(tokio::spawn(async move {
                poll_once(&feed_clone, &client_clone).await
            }));
        }

        for handle in handles {
            match handle.await {
                Ok(Ok(items)) => {
                    let mut inserted = 0usize;
                    for item in &items {
                        match db.insert_item_if_new(item) {
                            Ok(true) => inserted += 1,
                            Ok(false) => {}
                            Err(e) => eprintln!("[rss] DB error: {}", e),
                        }
                    }
                    if inserted > 0 {
                        eprintln!("[rss] {} new item(s) from feed", inserted);
                    }
                }
                Ok(Err(e)) => eprintln!("[rss] Fetch error: {}", e),
                Err(e) => eprintln!("[rss] Task error: {}", e),
            }
        }

        tokio::time::sleep(interval).await;
    }
}
