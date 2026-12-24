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
cargo xtask screenshots              # redraw the README screenshots (--check: compare only)
```

After a change to what the TUI draws (layout, panels, themes), redraw the screenshots and look at them before committing: the CI and the release gate fail while they are stale.

The CI (`.github/workflows/ci.yml`) runs fmt, clippy `-D warnings`, the tests and the screenshot check on macOS (`rust`, which GitHub's short macOS capacity may leave unstarted: required by the release only) and on Linux (`rust-linux`, the check a pull request must pass), and on Linux `cargo deny` and the notices, an osv-scanner pass on `Cargo.lock` for malicious packages and, on pull requests, commitlint on each commit (conventional commits, `commitlint.config.mjs`) with a preview of the release notes. SonarQube Cloud (`.github/workflows/sonar.yml`, `sonar-project.properties`) analyses `main` and the pull requests with the test coverage (cargo-llvm-cov) and clippy's findings; its automatic analysis must stay off. A pushed `vX.Y.Z` tag publishes the GitHub Release, its notes written by git-cliff (`cliff.toml`) from the commits since the previous tag. Tool versions are pinned in `.mise.toml`, third-party actions by hash (GitHub's own by tag, `.github/zizmor.yml`); Renovate (`.renovaterc.json`) moves both after 7 days. The release gate (`.claude/skills/release/scripts/release-check.sh`) keeps what the CI cannot run: every commit gated on its own, the real Homebrew cache and the app end to end.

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

- Three crates: `ma-veille-core` (`crates/core/`, what both programs use), `ma-veille-daemon` (`crates/daemon/`) and `ma-veille-tui` (`crates/tui/`, whose binary is `ma-veille`). Each lists only the dependencies its job needs: SQL in core, the network in the daemon, the terminal in the TUI. A crate missing from a `Cargo.toml` is a boundary, not an oversight. `crates/tui/` also refuses a clock read outside `App::now`, a keyboard read outside `crates/tui/src/events.rs` (`crates/tui/clippy.toml`) and an `eprint!` (its stderr is the screen: errors go to the status bar). `Cargo.toml`'s `[workspace.lints]` deny unwrap/expect, stdout prints and unsafe code outside tests: an exception is an `#[expect(…, reason = "…")]`.
- The repository's own tools are commands of `cargo xtask` (`xtask/src/main.rs`, alias in `.cargo/config.toml`), never shipped: `crates/` holds the app, `xtask/` what maintains it.
- A module's unit tests go in a file beside it (`crates/tui/src/app_tests.rs` for `crates/tui/src/app.rs`, declared with `#[path]`), never inline: that name is what keeps them out of the coverage.

- The TUI's state rules (reload, sidebar, filters, read state, highlights) live in `App` (`crates/tui/src/app.rs`), with plain-data inputs — `Reload` rather than a `Db`, indices rather than ratatui types — so they are tested without a database or a terminal, and a GUI could reuse them. `crates/tui/src/main.rs` only does I/O and maps keys to `App` methods.
- Source filtering is applied in-memory in `filtered_items()` (`crates/tui/src/app.rs`), never at the DB query level. This keeps sidebar counts accurate for all sources simultaneously.
- Feeds removed from `config.toml` are hidden in `App::apply_reload` (`crates/tui/src/app.rs`, `App.configured_feeds`), never deleted from the DB: the daemon must not delete items, as a config typo would erase history.
- `crates/core/src/config.rs` uses `ProjectDirs::from("", "", "ma-veille")` for app-owned paths. `crates/daemon/src/brew.rs` uses `BaseDirs::new().cache_dir()` for the Homebrew cache (read-only).
- Homebrew JWS payloads are raw JSON, not base64url — parse with `serde_json::from_str` directly. Homebrew 7 replaced `formula.jws.json` / `cask.jws.json` with `api/internal/packages.<bottle_tag>.jws.json` (different schema: maps keyed by name, `stable_version`, structured `license`, tagged `stable_dependencies`). The legacy pair is kept as a fallback for Homebrew 6 — validate parser changes, and reproduce a bug in reading it, against the real cache, not just fixtures.
- A bug that depends on timing (file watching, the brew debounce, the RSS poller's `Notify`) is diagnosed from a timeline of events, never from a single observation.
- Highlight detection compares item ids with `App.last_seen_id`, never per-source counts (`u` and read items change those), and skips the first reload (`last_seen_id` is `None` = startup, existing DB items are not "new").
- The daemon shares the feed list between the config watcher and the RSS task via `Arc<Mutex<Vec<FeedConfig>>>` + `Arc<Notify>`. `&Db` must never be held across `.await` — pass owned `Db` or call DB methods synchronously after async boundaries.
