# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```sh
cargo build                          # build both binaries
cargo build --release                # release build
cargo check                          # fast type-check without linking
cargo test                           # run all tests
cargo run --bin ma-veille-daemon     # run the background daemon
cargo run --bin ma-veille            # run the TUI
cargo run --example screenshots      # redraw the README screenshots (-- --check: compare only)
```

After a change to what the TUI draws (layout, panels, themes), redraw the screenshots and look at them before committing: the release gate fails while they are stale.

Config is read from `~/Library/Application Support/ma-veille/config.toml`. Copy `config.toml` (gitignored) from the repo root there when testing locally. The DB is created automatically at `~/Library/Application Support/ma-veille/ma-veille.db`.

## Documentation

- **[docs/features.md](docs/features.md)** — functional spec: what the app does, UI layout, all features
- **[docs/architecture.md](docs/architecture.md)** — technical architecture, data flow, concurrency model
- **[docs/configuration.md](docs/configuration.md)** — `config.toml` reference
- **[docs/keybindings.md](docs/keybindings.md)** — all keyboard shortcuts
- **[docs/themes.md](docs/themes.md)** — available themes
- **[docs/installation.md](docs/installation.md)** — setup, uninstall, daemon management

## Documentation

When adding or modifying a user-visible feature, invoke the `/update-docs` skill before committing.

## Key non-obvious facts

- The TUI's state rules (reload, sidebar, filters, read state, highlights) live in `App` (`src/app.rs`), with plain-data inputs — `Reload` rather than a `Db`, indices rather than ratatui types — so they are tested without a database or a terminal, and a GUI could reuse them. `src/bin/tui.rs` only does I/O and maps keys to `App` methods.
- Source filtering is applied in-memory in `filtered_items()` (`src/app.rs`), never at the DB query level. This keeps sidebar counts accurate for all sources simultaneously.
- Feeds removed from `config.toml` are hidden in `App::apply_reload` (`src/app.rs`, `App.configured_feeds`), never deleted from the DB: the daemon must not delete items, as a config typo would erase history.
- `src/config.rs` uses `ProjectDirs::from("", "", "ma-veille")` for app-owned paths. `src/brew.rs` uses `BaseDirs::new().cache_dir()` for the Homebrew cache (read-only).
- Homebrew JWS payloads are raw JSON, not base64url — parse with `serde_json::from_str` directly. Homebrew 7 replaced `formula.jws.json` / `cask.jws.json` with `api/internal/packages.<bottle_tag>.jws.json` (different schema: maps keyed by name, `stable_version`, structured `license`, tagged `stable_dependencies`). The legacy pair is kept as a fallback for Homebrew 6 — validate parser changes against the real cache, not just fixtures.
- Highlight detection compares item ids with `App.last_seen_id`, never per-source counts (`u` and read items change those), and skips the first reload (`last_seen_id` is `None` = startup, existing DB items are not "new").
- The daemon shares the feed list between the config watcher and the RSS task via `Arc<Mutex<Vec<FeedConfig>>>` + `Arc<Notify>`. `&Db` must never be held across `.await` — pass owned `Db` or call DB methods synchronously after async boundaries.
