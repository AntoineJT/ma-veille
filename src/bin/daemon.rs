// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use ma_veille::{brew, config::Config, db::Db, rss};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::load()?;
    let db = Db::open()?;

    eprintln!("[daemon] Starting ma-veille daemon");

    let initial_feeds = config
        .enabled_feeds()
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let poll_interval = config.app.poll_interval_secs;
    let brew_enabled = config.brew.enabled;

    // Shared feed list + notify: config watcher writes, RSS task reads.
    let feeds = Arc::new(Mutex::new(initial_feeds.clone()));
    let notify = Arc::new(Notify::new());

    let db_rss = Db::open()?;
    let rss_handle = if !initial_feeds.is_empty() {
        let feeds_rss = Arc::clone(&feeds);
        let notify_rss = Arc::clone(&notify);
        let handle = tokio::spawn(async move {
            if let Err(e) = rss::run_rss_task(db_rss, poll_interval, feeds_rss, notify_rss).await {
                eprintln!("[rss] Fatal: {}", e);
            }
        });
        Some(handle)
    } else {
        eprintln!("[daemon] No feeds configured — skipping RSS poller");
        None
    };

    // Watch config.toml: reload feed list and wake the RSS task immediately.
    let config_handle = if let Some(config_path) = ma_veille::config::config_path() {
        let feeds_cfg = Arc::clone(&feeds);
        let notify_cfg = Arc::clone(&notify);
        Some(tokio::task::spawn_blocking(move || {
            let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
            let mut watcher = match RecommendedWatcher::new(tx, notify::Config::default()) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("[config] Failed to create watcher: {}", e);
                    return;
                }
            };
            // Watch the parent dir so we also detect file creation
            let watch_target = if config_path.exists() {
                config_path.clone()
            } else {
                config_path.parent().unwrap_or(&config_path).to_path_buf()
            };
            if let Err(e) = watcher.watch(&watch_target, RecursiveMode::NonRecursive) {
                eprintln!("[config] Failed to watch: {}", e);
                return;
            }
            eprintln!("[config] Watching for config changes");
            for event_result in rx {
                match event_result {
                    Ok(event)
                        if matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_)) =>
                    {
                        match Config::load() {
                            Ok(new_cfg) => {
                                let new_feeds: Vec<_> =
                                    new_cfg.enabled_feeds().into_iter().cloned().collect();
                                *feeds_cfg.lock().unwrap() = new_feeds;
                                notify_cfg.notify_one();
                            }
                            Err(e) => eprintln!("[config] Failed to reload: {}", e),
                        }
                    }
                    Err(e) => eprintln!("[config] Watch error: {}", e),
                    _ => {}
                }
            }
        }))
    } else {
        None
    };

    let brew_handle = if brew_enabled {
        let db_brew = Db::open()?;
        Some(tokio::task::spawn_blocking(move || {
            if let Err(e) = brew::run_brew_watcher(db_brew) {
                eprintln!("[brew] Fatal: {}", e);
            }
        }))
    } else {
        eprintln!("[daemon] Brew watcher disabled");
        None
    };

    // Wait for tasks: None handle → block forever on that branch so the other can run.
    match (rss_handle, brew_handle) {
        (Some(rss), Some(brew)) => tokio::select! {
            _ = rss => {},
            _ = brew => {},
        },
        (Some(rss), None) => {
            let _ = rss.await;
        }
        (None, Some(brew)) => {
            let _ = brew.await;
        }
        (None, None) => {
            if let Some(cfg) = config_handle {
                let _ = cfg.await;
            }
        }
    }

    drop(db);
    Ok(())
}
