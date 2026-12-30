# CLAUDE.md

## Commands

```sh
cargo xtask check                    # every check of the CI this machine can run; name some to run only these
cargo test                           # run all tests
cargo run --bin ma-veille-daemon     # run the background daemon
cargo run --bin ma-veille            # run the TUI
cargo xtask screenshots              # redraw the README screenshots (--check: compare only)
cargo about generate THIRD-PARTY-NOTICES.md.hbs -o THIRD-PARTY-NOTICES.md   # after a dependency change
```

After a change to what the TUI draws (layout, panels, themes), redraw the screenshots and look at them before committing: `cargo xtask check` and the CI fail while they are stale.

A change is finished when `cargo xtask check` says OK on every line, for the worktree its first line names. Two safety nets come before: a Claude Code hook (`xtask/src/after_edit.rs`) formats and lints after each edit of a Rust file, and git hooks (`lefthook.yml`, installed once per clone with `mise install`, then `lefthook install`) refuse a commit that breaks the format, clippy, the screenshots, the notices or the commit conventions. They read the files on disk: with some left out of the commit, only the CI's `test-each-commit` job judges the commit itself.

On macOS, the config is `~/Library/Application Support/ma-veille/config.toml` (`config.toml.example` is a commented start) and the DB, created automatically, `ma-veille.db` beside it. `cargo run` uses both, as an installed copy does: the `/run-app` skill runs the app without touching them.

## Before writing code

Before implementing anything, go back over what the app already does: the docs below, the code that does something close, and what the libraries it already uses give. Code that rebuilds what is already there gets removed at review. When an additional library would do the job, judge whether it is worth it, and ask when in doubt.

## Open to anyone, on any system

The repository is public: someone on Linux, macOS or Windows must be able to contribute with what it holds.

- A tool the project needs is pinned in `.mise.toml`, so that `mise install` is the whole setup besides Rust. Never rely on one that happens to be on your machine.
- Skills, hooks and tools work on the three systems. Logic goes in `cargo xtask`, not in shell scripts; no step needs GNU-only or macOS-only options. A step one system cannot run (Homebrew, a terminal to drive) says so and what to do instead, and `cargo xtask` prints `SKIP` with the reason.
- Nothing refers to a personal path, skill or setting.

## CI and releases

- `main` takes changes only through pull requests, rebased or squashed. Five jobs of `.github/workflows/ci.yml` must pass: `test-linux` (fmt, clippy, tests, screenshots, the app end to end, the oldest supported Rust), `test-windows` (the first four of these steps, plus the daemon's end-to-end tests), `supply-chain` (`cargo deny`, the notices, and `cargo xtask check-update` on the pull requests of Renovate, some of which merge on their own), `malware` (osv-scanner on `Cargo.lock`) and `test-nix` (the package of `flake.nix`, on a NixOS machine). `pull-request.yml` judges the commits: `commit-messages` (commitlint: conventional commits whose subject says what changes, as each becomes a line of the release notes) and `test-each-commit` (fmt, clippy and tests on each commit but the last, which `test-linux` checks). Nothing in that file is required, so that a first contribution does not need clean commits: rebase when both pass, else squash, with a conventional subject written by hand, which nothing checks. `test-macos`, the same first four steps, is required by the release only: GitHub's short macOS capacity may leave it unstarted.
- `mutants.yml` runs cargo-mutants once a week and blocks nothing: its summary lists the changes to the code that no test notices. Start it there (`gh workflow run mutants.yml`) rather than on your machine, where the changed code could write to your real config.
- `program-sizes.yml` comments on a pull request with how it changes the size of the programs on each system, the memory they take (`tests/memory.py`, which starts the real ones) and the work they do (`crates/*/benches/speed.rs`, in instructions and in memory asked for), against the branch it targets. It blocks nothing. The memory is measured by `python3 tests/memory.py target/release` after a release build, not on your own Windows, where it would write over your data. The benchmarks run on Linux only: `mise install`, valgrind, then `cargo bench`.
- `workflow-security.yml` runs zizmor, which looks for security holes in the workflows themselves.
- SonarQube Cloud (`.github/workflows/sonar.yml`, `sonar-project.properties`) analyses `main` and the pull requests with the test coverage and clippy's findings; its automatic analysis must stay off.
- Tool versions are pinned in `.mise.toml`, third-party actions by hash (GitHub's own by tag, `.github/zizmor.yml`); Renovate (`.renovaterc.json`) moves both after 7 days. Cargo, from 1.100 on, applies the same delay to `Cargo.lock`, transitive dependencies included: `.cargo/config.toml` says how to take a security fix that cannot wait.
- A pushed `vX.Y.Z` tag publishes the GitHub Release: the Linux and Windows programs with their instructions (`packaging/`), and notes written by git-cliff (`cliff.toml`). Once `test-nix` passes too, the `stable` branch, which NixOS follows, moves to that release: never commit there. The `/release` skill prepares it; its gate (`cargo xtask release-check`) adds what the CI cannot run: the real Homebrew cache and the app end to end on macOS (`tests/e2e/run.sh`, which the CI runs on Linux).

## Documentation

Before committing a change that is visible to the user or structural, invoke the `/update-docs` skill.

- **[docs/features.md](docs/features.md)** — functional spec: what the app does, UI layout, all features
- **[docs/architecture.md](docs/architecture.md)** — technical architecture, data flow, concurrency model
- **[docs/configuration.md](docs/configuration.md)** — `config.toml` reference
- **[docs/keybindings.md](docs/keybindings.md)** — all keyboard shortcuts
- **[docs/themes.md](docs/themes.md)** — available themes
- **[docs/installation.md](docs/installation.md)** — setup, uninstall, daemon management

## Key non-obvious facts

- Three crates: `ma-veille-core` (`crates/core/`, what both programs use), `ma-veille-daemon` (`crates/daemon/`) and `ma-veille-tui` (`crates/tui/`, whose binary is `ma-veille`). Each lists only the dependencies its job needs: SQL in core, the network in the daemon, the terminal in the TUI. A crate missing from a `Cargo.toml` is a boundary, not an oversight. `Cargo.toml` alone does not hold it: `deny.toml` refuses the four main ones elsewhere, and anyhow in core, whose errors are typed. `crates/tui/` also refuses the daemon's writes to the DB (`Db::daemon()`: a user interface writes only what the user decides, such as `Db::mark_read`, and a future GUI gets the same rule), a clock read outside `App::now`, a keyboard read outside `crates/tui/src/events.rs` (`crates/tui/clippy.toml`) and an `eprint!` (its stderr is the screen: errors go to the status bar). `Cargo.toml`'s `[workspace.lints]` deny unwrap/expect, stdout prints and unsafe code outside tests: an exception is an `#[expect(…, reason = "…")]`.
- The repository's own tools are commands of `cargo xtask` (`xtask/src/main.rs`, alias in `.cargo/config.toml`), never shipped: `crates/` holds the app, `xtask/` what maintains it. `xtask` depends on nothing of the app, so that it runs while the app does not build; what draws the TUI is apart, in `xtask/screenshots/`.
- A module's unit tests go in a file beside it (`crates/tui/src/app_tests.rs` for `crates/tui/src/app.rs`, declared with `#[path]`), never inline: that name is what keeps them out of the coverage, and `crates/core/tests/layout.rs` checks it.
- The TUI's state rules (reload, sidebar, filters, read state, highlights) live in `App` (`crates/tui/src/app.rs`), with plain-data inputs — `Reload` rather than a `Db`, indices rather than ratatui types — so they are tested without a database or a terminal, and a GUI could reuse them. `App` names no ratatui type: what drawing keeps between two frames is in `View` (`crates/tui/src/ui.rs`). `crates/tui/src/main.rs` only does I/O, and `crates/tui/src/input.rs` maps keys to `App` methods.
- Source filtering is applied in-memory in `filtered_items()` (`crates/tui/src/app.rs`), never at the DB query level. This keeps sidebar counts accurate for all sources simultaneously.
- Feeds removed from `config.toml` are hidden in `App::apply_reload` (`crates/tui/src/app.rs`, `App.configured_feeds`), never deleted from the DB: the daemon must not delete items, as a config typo would erase history. Only the checkbox of the Feeds window's removal does. The TUI edits `config.toml` with `toml_edit` (`crates/core/src/config.rs`), never as text: comments and layout are the user's.
- `crates/core/src/config.rs` uses `ProjectDirs::from("", "", "ma-veille")` for app-owned paths. `crates/daemon/src/brew.rs` uses `HOMEBREW_CACHE`, else `BaseDirs::new().cache_dir()`, for the Homebrew cache (read-only).
- Homebrew JWS payloads are raw JSON, not base64url — parse with `serde_json::from_str` directly. Homebrew 7 replaced `formula.jws.json` / `cask.jws.json` with `api/internal/packages.<bottle_tag>.jws.json` (different schema: maps keyed by name, `stable_version`, structured `license`, tagged `stable_dependencies`). The legacy pair is kept as a fallback for Homebrew 6 — validate parser changes, and reproduce a bug in reading it, against the real cache, not just fixtures.
- New Homebrew packages are detected against ma-veille's own `brew_known_names` table, never against Homebrew's `*_names.before.txt`: Homebrew rotates it and leaves it missing at times, which once stored its whole catalogue (16k items) as new.
- A bug that depends on timing (file watching, the brew debounce, the RSS poller's wake-up) is diagnosed from a timeline of events, never from a single observation.
- Highlight detection compares item ids with `App.last_seen_id`, never per-source counts (`u` and read items change those), and skips the first reload (`last_seen_id` is `None` = startup, existing DB items are not "new").
- The config watcher sends the feed list to the RSS task through a `tokio::sync::watch` channel, which wakes it only when the list changed. `&Db` must never be held across `.await` — pass owned `Db` or call DB methods synchronously after async boundaries.
