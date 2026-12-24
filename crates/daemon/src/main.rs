// SPDX-License-Identifier: GPL-3.0-or-later

mod brew;
mod rss;

use anyhow::Result;
use ma_veille_core::{config::Config, db::Db};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[tokio::main]
async fn main() -> Result<()> {
    if ma_veille_core::version_requested(std::env::args()) {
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
        .max(ma_veille_core::config::MIN_POLL_INTERVAL_SECS);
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
    let _config_handle = if let Some(config_path) = ma_veille_core::config::config_path() {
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
            // Directories rather than the file, which may not exist yet, and which an editor
            // may replace: on Linux a watch follows the old file, not its name.
            let watched = config_files(&config_path);
            let mut watching = false;
            for dir in watched.iter().filter_map(|file| file.parent()) {
                match watcher.watch(dir, RecursiveMode::NonRecursive) {
                    Ok(()) => watching = true,
                    Err(e) => eprintln!("[config] Failed to watch {}: {}", dir.display(), e),
                }
            }
            if !watching {
                return;
            }
            eprintln!("[config] Watching for config changes");
            for event_result in rx {
                match event_result {
                    // On macOS the database lives beside config.toml: only events about the
                    // config count, or every database write would wake the poller into
                    // fetching every feed. Matched by name, as FSEvents may report a
                    // canonical path.
                    Ok(event)
                        if matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
                            && event.paths.iter().any(|changed| {
                                watched.iter().any(|w| w.file_name() == changed.file_name())
                            }) =>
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

/// The files whose changes are changes of the config: `config.toml`, in its directory, which
/// is created when missing so that it can be watched, and the file it links to, if any (a
/// dotfiles setup), as an edit there is not reported at the link.
fn config_files(config_path: &Path) -> Vec<PathBuf> {
    if let Some(dir) = config_path.parent()
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        eprintln!("[config] Failed to create {}: {}", dir.display(), e);
    }
    let mut files = vec![config_path.to_path_buf()];
    if config_path.is_symlink()
        && let Ok(target) = config_path.canonicalize()
    {
        files.push(target);
    }
    files
}
