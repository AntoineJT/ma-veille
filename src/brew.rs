use anyhow::Result;
use chrono::Utc;
use directories::BaseDirs;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use crate::db::Db;
use crate::models::{Item, SourceKind};

pub fn brew_cache_dir() -> PathBuf {
    BaseDirs::new()
        .expect("Could not determine system cache directory")
        .cache_dir()
        .join("Homebrew/api")
}

fn read_name_set(path: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn diff_names(current: &Path, before: &Path) -> Vec<String> {
    let current_set = read_name_set(current);
    let before_set = read_name_set(before);
    current_set.difference(&before_set).cloned().collect()
}

fn make_brew_items(names: Vec<String>, subkind: &str) -> Vec<Item> {
    let now = Utc::now();
    names
        .into_iter()
        .map(|name| Item {
            id: 0,
            guid: format!("brew:{}:{}", subkind, name),
            source_name: "Homebrew".to_string(),
            title: format!("New {}: {}", subkind, name),
            url: Some(format!(
                "https://formulae.brew.sh/{}/{}",
                subkind, name
            )),
            summary: None,
            published_at: Some(now),
            fetched_at: now,
            read: false,
            kind: SourceKind::Brew,
        })
        .collect()
}

fn handle_update(cache_dir: &Path, db: &Db) -> Result<()> {
    let formula_current = cache_dir.join("formula_names.txt");
    let formula_before = cache_dir.join("formula_names.before.txt");
    let cask_current = cache_dir.join("cask_names.txt");
    let cask_before = cache_dir.join("cask_names.before.txt");

    let new_formulae = diff_names(&formula_current, &formula_before);
    let new_casks = diff_names(&cask_current, &cask_before);

    let all_items: Vec<Item> = make_brew_items(new_formulae, "formula")
        .into_iter()
        .chain(make_brew_items(new_casks, "cask"))
        .collect();

    let mut inserted = 0usize;
    for item in &all_items {
        if db.insert_item_if_new(item)? {
            inserted += 1;
        }
    }

    if inserted > 0 {
        eprintln!("[brew] {} new package(s) detected", inserted);
    }

    Ok(())
}

pub fn run_brew_watcher(db: Db) -> Result<()> {
    let cache_dir = brew_cache_dir();
    let formula_path = cache_dir.join("formula_names.txt");
    let cask_path = cache_dir.join("cask_names.txt");

    if !cache_dir.exists() {
        eprintln!("[brew] Cache directory not found: {}", cache_dir.display());
        return Ok(());
    }

    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = RecommendedWatcher::new(tx, notify::Config::default())?;

    watcher.watch(&formula_path, RecursiveMode::NonRecursive)?;
    watcher.watch(&cask_path, RecursiveMode::NonRecursive)?;

    // Process the current diff immediately so existing new packages are visible on startup.
    if let Err(e) = handle_update(&cache_dir, &db) {
        eprintln!("[brew] Error on initial diff: {}", e);
    }

    eprintln!("[brew] Watching {} for updates", cache_dir.display());

    for event_result in rx {
        match event_result {
            Ok(event) => {
                if matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_)) {
                    // Debounce: both files update together; a short sleep lets both settle
                    std::thread::sleep(Duration::from_millis(200));
                    if let Err(e) = handle_update(&cache_dir, &db) {
                        eprintln!("[brew] Error processing update: {}", e);
                    }
                }
            }
            Err(e) => eprintln!("[brew] Watch error: {}", e),
        }
    }

    Ok(())
}
