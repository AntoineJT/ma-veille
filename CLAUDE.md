# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```sh
cargo build                          # build both binaries
cargo build --release                # release build
cargo check                          # fast type-check without linking
cargo run --bin ma-veille-daemon     # run the background daemon
cargo run --bin ma-veille-tui        # run the TUI
```

Config is read from `~/Library/Application Support/ma-veille/config.toml`. Copy `config.toml` (gitignored) from the repo root there when testing locally. The DB is created automatically at `~/Library/Application Support/ma-veille/ma-veille.db`.

## Architecture

Two binaries share a common library (`src/lib.rs`):

- **`ma-veille-daemon`** (`src/bin/daemon.rs`) — long-running background service. Spawns two concurrent tasks: an RSS/Atom poller (`src/rss.rs`) and a Homebrew file watcher (`src/brew.rs`). Both write directly to SQLite. Intended to run as a macOS launchd agent.

- **`ma-veille-tui`** (`src/bin/tui.rs`) — ratatui terminal UI. Pure reader: polls SQLite every 5 seconds for new items, writes only `read` status back. Communicates internally via a `tokio::sync::mpsc` channel (`AppEvent` in `src/events.rs`).

### Brew integration

Homebrew 4.x (API mode) writes `formula_names.txt` / `cask_names.txt` and their `.before.txt` snapshots to `~/Library/Caches/Homebrew/api/` on every `brew update`. The daemon watches these files with `notify` (FSEvents) and diffs them to detect new formulae/casks (`src/brew.rs`).

### Key data flow

```
brew update  →  FSEvents on formula_names.txt  →  brew.rs  →  SQLite
RSS feeds    →  periodic reqwest fetch          →  rss.rs   →  SQLite
                                                                  ↓
                                                           ma-veille-tui
                                                        (DbPoll every 5s)
```

### Source filtering

All items are always loaded from SQLite without a source filter. The `source_filter` on `App` is applied in-memory inside `filtered_items()` (`src/app.rs`). This keeps source counts in the sidebar accurate for all sources simultaneously.

### Config & paths

`src/config.rs` uses `ProjectDirs::from("", "", "ma-veille")` for app-owned paths (config, DB). `src/brew.rs` uses `BaseDirs::new().cache_dir()` for the Homebrew cache (a system path the app only reads).
