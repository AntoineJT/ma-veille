// SPDX-License-Identifier: GPL-3.0-or-later

//! Watches config.toml, so that a feed added or removed needs no restart of the daemon.

use ma_veille_core::config::{Config, FeedConfig};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError, mpsc};
use tokio::sync::Notify;

/// Puts the feeds of `config_path` in `feeds` each time it changes, and wakes the RSS task
/// through `wake`. Blocks as long as the daemon runs, unless nothing can be watched.
pub fn run(config_path: &Path, feeds: &Mutex<Vec<FeedConfig>>, wake: &Notify) {
    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = match RecommendedWatcher::new(tx, notify::Config::default()) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[config] Failed to create watcher: {}", e);
            return;
        }
    };
    let files = config_files(config_path);
    if !watch_directories(&mut watcher, &files) {
        return;
    }
    eprintln!("[config] Watching for config changes");
    for event in rx {
        match event {
            Ok(event) if changes_one_of(&event, &files) => reload(feeds, wake),
            Err(e) => eprintln!("[config] Watch error: {}", e),
            _ => {}
        }
    }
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

/// Watches the directories of `files`, and says whether at least one could be. Directories
/// rather than the files, which may not exist yet, and which an editor may replace: on Linux
/// a watch follows the old file, not its name.
fn watch_directories(watcher: &mut RecommendedWatcher, files: &[PathBuf]) -> bool {
    let mut watching = false;
    for dir in files.iter().filter_map(|file| file.parent()) {
        match watcher.watch(dir, RecursiveMode::NonRecursive) {
            Ok(()) => watching = true,
            Err(e) => eprintln!("[config] Failed to watch {}: {}", dir.display(), e),
        }
    }
    watching
}

/// Whether `event` is a change of one of `files`. On macOS the database lives beside
/// config.toml: without this, every database write would wake the poller into fetching every
/// feed. Matched by name, as FSEvents may report a canonical path.
fn changes_one_of(event: &Event, files: &[PathBuf]) -> bool {
    matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
        && event.paths.iter().any(|changed| {
            files
                .iter()
                .any(|file| file.file_name() == changed.file_name())
        })
}

/// Rereads the config. One that cannot be read, half typed say, leaves the feeds as they are.
fn reload(feeds: &Mutex<Vec<FeedConfig>>, wake: &Notify) {
    match Config::load() {
        Ok(config) => {
            // A panic while the RSS task held the lock left a whole list: replace it rather
            // than stop watching the config.
            *feeds.lock().unwrap_or_else(PoisonError::into_inner) = config.enabled_feeds();
            wake.notify_one();
        }
        Err(e) => eprintln!("[config] Failed to reload: {:#}", e),
    }
}
