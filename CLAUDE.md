# CLAUDE.md

## Commands

```sh
cargo test                           # run all tests
cargo clippy --all-targets -- -D warnings
cargo run --bin ma-veille-daemon     # run the background daemon
cargo run --bin ma-veille            # run the TUI
cargo xtask screenshots              # redraw the README screenshots (--check: compare only)
cargo about generate THIRD-PARTY-NOTICES.md.hbs -o THIRD-PARTY-NOTICES.md   # after a dependency change
```

After a change to what the TUI draws (layout, panels, themes), redraw the screenshots and look at them before committing: the CI and `cargo xtask release-check` fail while they are stale.

On macOS, the config is `~/Library/Application Support/ma-veille/config.toml` (`config.toml.example` is a commented start) and the DB, created automatically, `ma-veille.db` beside it. `cargo run` uses both, as an installed copy does: the `/run-app` skill runs the app without touching them.

## CI and releases

- `main` takes changes only through pull requests, rebased or squashed. Six jobs of `.github/workflows/ci.yml` must pass: `test-linux` (fmt, clippy, tests, screenshots, the app end to end, the oldest supported Rust), `test-windows` (the first four of these steps, plus the daemon's end-to-end tests), `supply-chain` (`cargo deny`, the notices), `malware` (osv-scanner on `Cargo.lock`), `commits` (commitlint: conventional commits, as each becomes a line of the release notes) and `each-commit` (fmt, clippy and tests on each commit but the last, which `test-linux` checks). `test-macos`, the same first four steps, is required by the release only: GitHub's short macOS capacity may leave it unstarted.
- SonarQube Cloud (`.github/workflows/sonar.yml`, `sonar-project.properties`) analyses `main` and the pull requests with the test coverage and clippy's findings; its automatic analysis must stay off.
- Tool versions are pinned in `.mise.toml`, third-party actions by hash (GitHub's own by tag, `.github/zizmor.yml`); Renovate (`.renovaterc.json`) moves both after 7 days.
- A pushed `vX.Y.Z` tag publishes the GitHub Release: the Linux and Windows programs with their instructions (`packaging/`), and notes written by git-cliff (`cliff.toml`). The `/release` skill prepares it; its gate (`cargo xtask release-check`) adds what the CI cannot run: the real Homebrew cache and the app end to end on macOS (`tests/e2e/run.sh`, which the CI runs on Linux).

## Documentation

Before committing a change that is visible to the user or structural, invoke the `/update-docs` skill.

- **[docs/features.md](docs/features.md)** — functional spec: what the app does, UI layout, all features
- **[docs/architecture.md](docs/architecture.md)** — technical architecture, data flow, concurrency model
- **[docs/configuration.md](docs/configuration.md)** — `config.toml` reference
- **[docs/keybindings.md](docs/keybindings.md)** — all keyboard shortcuts
- **[docs/themes.md](docs/themes.md)** — available themes
- **[docs/installation.md](docs/installation.md)** — setup, uninstall, daemon management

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
