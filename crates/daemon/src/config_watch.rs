// SPDX-License-Identifier: GPL-3.0-or-later

//! Watches config.toml, so that a feed added or removed needs no restart of the daemon.

use anyhow::{Result, bail};
use ma_veille_core::config::{Config, FeedConfig};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use tokio::sync::watch;

/// Tells when config.toml changes.
pub struct ConfigWatch {
    files: Vec<PathBuf>,
    events: mpsc::Receiver<notify::Result<Event>>,
    /// Stops watching when dropped.
    _watcher: RecommendedWatcher,
}

impl ConfigWatch {
    /// `None` when nothing can be watched, which is logged.
    pub fn start(config_path: &Path) -> Option<Self> {
        let (tx, events) = mpsc::channel();
        let mut watcher = match RecommendedWatcher::new(tx, notify::Config::default()) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("[config] Failed to create watcher: {}", e);
                return None;
            }
        };
        let files = config_files(config_path);
        if !watch_directories(&mut watcher, &files) {
            return None;
        }
        eprintln!("[config] Watching for config changes");
        Some(Self {
            files,
            events,
            _watcher: watcher,
        })
    }

    /// Blocks until the config changes; `false` when the watch has ended.
    fn wait_for_change(&self) -> bool {
        for event in &self.events {
            match event {
                Ok(event) if changes_one_of(&event, &self.files) => return true,
                Err(e) => eprintln!("[config] Watch error: {}", e),
                _ => {}
            }
        }
        false
    }

    /// The config, once it can be read. Waits for a mistake in it to be repaired rather than
    /// start on the default settings: they would watch Homebrew for someone who turned it
    /// off.
    pub fn valid_config(&self) -> Result<Config> {
        loop {
            match Config::load() {
                Ok(config) => return Ok(config),
                Err(e) => eprintln!("[config] Waiting for a change: {e}"),
            }
            if !self.wait_for_change() {
                bail!("config.toml has a mistake and is no longer watched");
            }
        }
    }

    /// Sends the feeds of the config each time they change. Blocks as long as the daemon runs.
    pub fn follow_feeds(self, feeds: &watch::Sender<Vec<FeedConfig>>) {
        while self.wait_for_change() {
            reload(feeds);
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
/// config.toml: without this, every database write would have the config read again. Matched by
/// name, as FSEvents may report a canonical path.
fn changes_one_of(event: &Event, files: &[PathBuf]) -> bool {
    matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
        && event.paths.iter().any(|changed| {
            files
                .iter()
                .any(|file| file.file_name() == changed.file_name())
        })
}

/// Rereads the config. One that cannot be read, half typed say, leaves the feeds as they are.
fn reload(feeds: &watch::Sender<Vec<FeedConfig>>) {
    match Config::load() {
        Ok(config) => {
            let new = config.enabled_feeds();
            // The RSS task fetches every feed when told: not for a change of theme.
            feeds.send_if_modified(|feeds| {
                let changed = *feeds != new;
                *feeds = new;
                changed
            });
        }
        Err(e) => eprintln!("[config] Failed to reload: {}", e),
    }
}
