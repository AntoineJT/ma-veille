# Architecture

## Overview

Two binaries sharing a common library (`src/lib.rs`):

- **`ma-veille-daemon`** — background service. Watches Homebrew and polls RSS feeds. Writes to SQLite. Intended to run as a macOS launchd agent.
- **`ma-veille`** — ratatui terminal UI. Pure reader: polls SQLite every 5 seconds, writes only `read` status back.

Communication between the two is exclusively through the shared SQLite database. No IPC, no sockets.

```
brew update  →  FSEvents on formula_names.txt  →  brew.rs  →  SQLite
RSS feeds    →  periodic reqwest fetch          →  rss.rs   →  SQLite
                                                                  ↓
                                                           ma-veille
                                                        (DbPoll every 5s)
```

## Daemon

`src/bin/daemon.rs` spawns two concurrent tasks:

- **RSS poller** (`src/rss.rs`): polls all enabled feeds at `poll_interval_secs`, inserts new items via `INSERT OR IGNORE` on `guid`.
- **Brew watcher** (`src/brew.rs`): uses `notify` (FSEvents on macOS) to watch `formula_names.txt` and `cask_names.txt` in `~/Library/Caches/Homebrew/api/`. On change, diffs against `.before.txt` to find new packages, enriches them with metadata from `formula.jws.json` / `cask.jws.json`, then inserts and refreshes the DB.

Both tasks write directly to SQLite with no shared state between them.

## TUI

`src/bin/tui.rs` runs a `tokio::main` event loop consuming a `tokio::sync::mpsc` channel:

- **Input task** (OS thread): crossterm keyboard events → `AppEvent::Terminal`
- **DbPoll timer** (tokio task): fires every 5s → `AppEvent::DbPoll`
- **Tick timer** (tokio task): fires every 200ms → `AppEvent::Tick` for smooth rendering

`App` state (`src/app.rs`) holds all UI state. Source filtering is applied in-memory inside `filtered_items()` — all items are always loaded from the DB without a source filter, so sidebar counts remain accurate for all sources simultaneously.

## Source filtering

`App.source_filter: Option<String>` is applied in `filtered_items()`. Hidden sources (`App.hidden_sources: HashSet<String>`) are also filtered there. Both are session-only (not persisted).

## Highlight detection

When a `DbPoll` loads more items than the previous snapshot, the affected sources are marked in `App.highlight_sources: HashMap<String, Instant>`. The sidebar displays them with a distinct color for `HIGHLIGHT_DURATION_MS` (1500ms). The first load is skipped (empty previous snapshot = startup, not new items).

## Database

Single SQLite file at `~/Library/Application Support/ma-veille/ma-veille.db`.

Schema: one `items` table with `guid` UNIQUE for deduplication. Two indexes: `read` and `fetched_at DESC`.

Config and DB paths are resolved via `directories::ProjectDirs::from("", "", "ma-veille")`. The Homebrew cache path uses `directories::BaseDirs::new().cache_dir()`.
