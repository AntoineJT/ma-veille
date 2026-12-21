# Architecture

## Overview

Two binaries sharing a common library (`src/lib.rs`):

- **`ma-veille-daemon`** — background service. Watches Homebrew and polls RSS feeds. Writes to SQLite. Runs as a macOS launchd agent, registered by `brew services`.
- **`ma-veille`** — ratatui terminal UI. Pure reader: polls SQLite every 5 seconds, writes only `read` status back.

Communication between the two is exclusively through the shared SQLite database. No IPC, no sockets.

```
brew update        →  FSEvents on formula_names.txt  →  brew.rs  →  SQLite
RSS feeds          →  periodic reqwest fetch          →  rss.rs   →  SQLite
config.toml write  →  FSEvents on config.toml         →  daemon   →  rss.rs (immediate poll)
                                                                         ↓
                                                                  ma-veille
                                                               (DbPoll every 5s)
```

## Daemon

`src/bin/daemon.rs` spawns three concurrent tasks:

- **RSS poller** (`src/rss.rs`): holds a shared `Arc<Mutex<Vec<FeedConfig>>>` and a `tokio::sync::Notify`. Polls all feeds at `poll_interval_secs`. The config watcher's `Notify` cuts the wait short, so a feed added to `config.toml` is polled at once, with all the others.
- **Brew watcher** (`src/brew.rs`): uses `notify` (FSEvents on macOS) to watch `formula_names.txt` and `cask_names.txt` in `~/Library/Caches/Homebrew/api/`. On change, diffs against `.before.txt` to find new packages (a missing or empty `.before.txt` is no baseline, so nothing is reported, as Homebrew itself does; more than 1,000 new names at once means the two files do not match, and nothing is reported either), enriches them with metadata from the JWS cache, then inserts new items and refreshes the summary of every existing Homebrew item. Metadata comes from `internal/packages.<bottle_tag>.jws.json` (Homebrew ≥ 7: one payload with `formulae` and `casks` maps keyed by name; the license is a DSL rendered back to an SPDX expression; `:build`/`:test` dependencies are dropped). When that file is missing or unparseable it falls back to the legacy `formula.jws.json` / `cask.jws.json` arrays (Homebrew 6), still supported for now.
- **Config watcher** (`src/bin/daemon.rs`): watches `config.toml` for modifications (FSEvents). On change, reloads the config, updates the shared `Arc<Mutex<feeds>>`, and calls `Notify::notify_one()` to wake the RSS poller immediately — bypassing the sleep interval.

The RSS poller and config watcher share state via `Arc<Mutex<Vec<FeedConfig>>>` + `Arc<Notify>`. The Brew watcher writes directly to SQLite with no shared state with the others.

The tasks fail independently. When the Brew watcher stops (no Homebrew cache, or one without its names files), the daemon logs it and RSS keeps running. When the RSS poller stops, which only a fatal error does, the daemon exits with status 1, so that launchd / `brew services` restarts it.

## TUI

`src/bin/tui.rs` runs a `tokio::main` event loop consuming a `tokio::sync::mpsc` channel:

- **Input task** (OS thread): crossterm keyboard events → `AppEvent::Terminal`
- **DbPoll timer** (tokio task): fires every 5s → `AppEvent::DbPoll`
- **Tick timer** (tokio task): fires every 200ms → `AppEvent::Tick` for smooth rendering

`App` state (`src/app.rs`) holds all UI state. Source filtering is applied in-memory inside `filtered_items()` — all items are always loaded from the DB without a source filter, so sidebar counts remain accurate for all sources simultaneously.

## Source filtering

`App.source_filter: Option<String>` is applied in `filtered_items()`. Hidden sources (`App.hidden_sources: HashSet<String>`) are also filtered there. Both are session-only (not persisted).

Feeds removed from `config.toml` are dropped earlier, in `App::apply_reload` (`src/app.rs`), which takes what `Reload::read` got from the DB: `App.configured_feeds` holds the `[[feeds]]` names, reread from `config.toml` on every `DbPoll` (`reread_feed_names`: the last good set is kept while the file is missing, empty or does not parse — an editor saving it). RSS items, sidebar entries and `source_counts` outside it are removed from what the TUI holds, never from the DB; built-in sources are kept. `apply_highlights` runs before that, so a feed added back does not flash its old items as new. A `source_filter` on a source that is no longer listed is cleared.

## Highlight detection

After each reload, the sources of the items whose id is above `App.last_seen_id` (the highest id loaded before) are marked in `App.highlight_sources: HashMap<String, Instant>`. Item ids come from `AUTOINCREMENT`, so they only grow and are never reused: a raised count from `u` or a read item meanwhile cannot fake or hide a new one. The sidebar displays them with a distinct color for `HIGHLIGHT_DURATION_MS` (1500ms). The first load is skipped (`last_seen_id` is `None` until then: startup, not new items).

The sidebar's `(unread/total)` counts come from `Db::source_counts`, a `GROUP BY` over the whole table, not from the loaded items, which lack the read ones when they are hidden.

## Database

Single SQLite file at `~/Library/Application Support/ma-veille/ma-veille.db`.

Schema: one `items` table with `guid` UNIQUE for deduplication. Two indexes: `read` and `fetched_at DESC`.

Config and DB paths are resolved via `directories::ProjectDirs::from("", "", "ma-veille")`. The Homebrew cache path uses `directories::BaseDirs::new().cache_dir()`.
