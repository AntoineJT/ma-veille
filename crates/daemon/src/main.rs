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
use tokio::sync::watch;

#[tokio::main]
async fn main() -> Result<()> {
    // Before the config and the database: --version and --help need neither.
    clap::command!("ma-veille-daemon").get_matches();

    eprintln!("[daemon] Starting ma-veille daemon");

    // Watched before it is read, so that no change falls between the two.
    let config_path = config::config_path().context("Could not determine config directory")?;
    let mut config_watch = ConfigWatch::start(&config_path);
    let config = match &mut config_watch {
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

    // The config watcher sends the feed list, the RSS task reads it.
    let (feeds_sender, feeds) = watch::channel(initial_feeds.clone());

    let db_rss = Db::open()?;
    if initial_feeds.is_empty() {
        eprintln!("[daemon] No feeds configured yet — RSS poller idle until one is added");
    }

    // Reloads the feed list when config.toml changes, and wakes the RSS task.
    if let Some(watch) = config_watch {
        std::thread::spawn(move || watch.follow_feeds(&feeds_sender));
    }

    // It may stop (no Homebrew, a cache without its names files): RSS does not depend on it,
    // so it keeps running alone.
    if config.brew.enabled {
        let db_brew = Db::open()?;
        std::thread::spawn(move || {
            if let Err(e) = brew::run_brew_watcher(db_brew) {
                eprintln!("[brew] Fatal: {:#}", e);
            }
            eprintln!("[brew] Watcher stopped; RSS polling continues");
        });
    } else {
        eprintln!("[daemon] Brew watcher disabled");
    }

    // Even without a feed: the config watcher can add some while the daemon runs. The poller
    // only ends on a fatal error, which ends the daemon, so that the service manager restarts it.
    rss::run_rss_task(db_rss, poll_interval, feeds)
        .await
        .context("Fatal: the RSS poller stopped")
}
