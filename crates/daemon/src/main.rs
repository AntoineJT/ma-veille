// SPDX-License-Identifier: GPL-3.0-or-later

mod brew;
mod config_watch;
mod rss;

use anyhow::{Context, Result};
use config_watch::ConfigWatch;
use ma_veille_core::{
    config::{self, Config},
    db::Db,
};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[tokio::main]
async fn main() -> Result<()> {
    // Before the config and the database: --version and --help need neither.
    clap::command!("ma-veille-daemon").get_matches();

    eprintln!("[daemon] Starting ma-veille daemon");

    // Watched before it is read, so that no change falls between the two.
    let config_path = config::config_path().context("Could not determine config directory")?;
    let config_watch = ConfigWatch::start(&config_path);
    let config = match &config_watch {
        Some(watch) => watch.valid_config()?,
        None => Config::load()?,
    };

    let initial_feeds = config.enabled_feeds();
    let poll_interval = config
        .app
        .poll_interval_secs
        .max(ma_veille_core::config::MIN_POLL_INTERVAL_SECS);
    if poll_interval != config.app.poll_interval_secs {
        eprintln!(
            "[daemon] poll_interval_secs = {} is below the minimum; using {}",
            config.app.poll_interval_secs, poll_interval
        );
    }

    // Shared feed list + notify: config watcher writes, RSS task reads.
    let feeds = Arc::new(Mutex::new(initial_feeds.clone()));
    let notify = Arc::new(Notify::new());

    let db_rss = Db::open()?;
    if initial_feeds.is_empty() {
        eprintln!("[daemon] No feeds configured yet — RSS poller idle until one is added");
    }
    // Spawned unconditionally: the config watcher can add feeds at runtime, so a
    // poller must already be waiting on `notify` to pick them up. Gating this on the
    // initial list left a fresh install (no feeds) with nothing to wake.
    let rss_handle = {
        let feeds_rss = Arc::clone(&feeds);
        let notify_rss = Arc::clone(&notify);
        tokio::spawn(async move {
            if let Err(e) = rss::run_rss_task(db_rss, poll_interval, feeds_rss, notify_rss).await {
                eprintln!("[rss] Fatal: {:#}", e);
            }
        })
    };

    // Reloads the feed list when config.toml changes, and wakes the RSS task.
    if let Some(watch) = config_watch {
        tokio::task::spawn_blocking(move || watch.follow_feeds(&feeds, &notify));
    }

    // It may stop (no Homebrew, a cache without its names files): RSS does not depend on it,
    // so it keeps running alone.
    if config.brew.enabled {
        let db_brew = Db::open()?;
        tokio::task::spawn_blocking(move || {
            if let Err(e) = brew::run_brew_watcher(db_brew) {
                eprintln!("[brew] Fatal: {:#}", e);
            }
            eprintln!("[brew] Watcher stopped; RSS polling continues");
        });
    } else {
        eprintln!("[daemon] Brew watcher disabled");
    }

    // The RSS poller only ends on a fatal error. Exit then rather than return: the
    // config and brew threads block in `spawn_blocking`, so dropping the runtime would
    // wait for them forever, and a process that never exits is never restarted by
    // launchd / `brew services`.
    let _ = rss_handle.await;
    eprintln!("[daemon] RSS poller stopped; exiting so the service manager restarts it");
    std::process::exit(1);
}
