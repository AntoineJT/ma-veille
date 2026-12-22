// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use ma_veille::daemon::{brew, rss};
use ma_veille::shared::{config::Config, db::Db};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[tokio::main]
async fn main() -> Result<()> {
    if ma_veille::version_requested(std::env::args()) {
        #[expect(clippy::print_stdout, reason = "--version answers on stdout")]
        {
            println!("ma-veille-daemon {}", env!("CARGO_PKG_VERSION"));
        }
        return Ok(());
    }

    let config = Config::load()?;

    eprintln!("[daemon] Starting ma-veille daemon");

    let initial_feeds = config.enabled_feeds();
    let poll_interval = config
        .app
        .poll_interval_secs
        .max(ma_veille::shared::config::MIN_POLL_INTERVAL_SECS);
    if poll_interval != config.app.poll_interval_secs {
        eprintln!(
            "[daemon] poll_interval_secs = {} is below the minimum; using {}",
            config.app.poll_interval_secs, poll_interval
        );
    }
    let brew_enabled = config.brew.enabled;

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
                eprintln!("[rss] Fatal: {}", e);
            }
        })
    };

    // Watch config.toml: reload feed list and wake the RSS task immediately.
    let _config_handle = if let Some(config_path) = ma_veille::shared::config::config_path() {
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
            let watching_dir = !config_path.exists();
            let watch_target = if watching_dir {
                config_path.parent().unwrap_or(&config_path).to_path_buf()
            } else {
                config_path.clone()
            };
            if let Err(e) = watcher.watch(&watch_target, RecursiveMode::NonRecursive) {
                eprintln!("[config] Failed to watch: {}", e);
                return;
            }
            eprintln!("[config] Watching for config changes");
            for event_result in rx {
                match event_result {
                    // Without config.toml at startup the whole directory is watched, and
                    // the database lives there too: only events about config.toml count,
                    // or every database write would wake the poller into fetching every
                    // feed. Matched by name, as FSEvents may report a canonical path.
                    // A watched file needs no filter — and must not get one: a symlinked
                    // config.toml reports its edits under the target's name.
                    Ok(event)
                        if matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
                            && (!watching_dir
                                || event
                                    .paths
                                    .iter()
                                    .any(|p| p.file_name() == config_path.file_name())) =>
                    {
                        match Config::load() {
                            Ok(new_cfg) => {
                                // A panic while the RSS task held the lock left a whole
                                // list: replace it rather than stop watching the config.
                                *feeds_cfg
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                                    new_cfg.enabled_feeds();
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

    // The brew watcher may stop (no Homebrew, a cache without its names files): RSS
    // does not depend on it, so it keeps running alone.
    if let Some(brew) = brew_handle {
        tokio::spawn(async move {
            let _ = brew.await;
            eprintln!("[brew] Watcher stopped; RSS polling continues");
        });
    }

    // The RSS poller only ends on a fatal error. Exit then rather than return: the
    // config and brew threads block in `spawn_blocking`, so dropping the runtime would
    // wait for them forever, and a process that never exits is never restarted by
    // launchd / `brew services`.
    let _ = rss_handle.await;
    eprintln!("[daemon] RSS poller stopped; exiting so the service manager restarts it");
    std::process::exit(1);
}
