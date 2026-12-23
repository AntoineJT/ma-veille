<a href="COPYING"><img src="docs/assets/gplv3-or-later.png" alt="License: GPL-3.0-or-later" width="150" height="63"></a>

# ma-veille

A personal tech-watch aggregator for the terminal. It collects updates from RSS/Atom
feeds and from Homebrew, keeps them on your machine, and lets you browse
them in a keyboard-driven TUI.

No account, no cloud, no sync — everything stays on your machine.

![ma-veille in the dark theme: sources, items and the detail of a This Week in Rust issue](docs/assets/screenshots/ma-veille-dark.svg)

## Features

- **RSS / Atom feeds** — any feed URL. GitHub releases (`…/releases.atom`), YouTube
  channels and lobste.rs tag feeds all work as ordinary entries.
- **Homebrew, built in** — detects new formulae and casks when `brew update` runs, and
  pulls description, version, license, homepage and dependencies straight from the local
  Homebrew cache. No network request.
- **Feeds follow `config.toml`** — edit the file and the sidebar, counts and items follow
  within seconds; a removed feed's items stay in the database, hidden, and come back if
  you add it again.
- **Readable summaries** — HTML from feeds is turned into plain text: paragraphs, lists
  and tables keep their layout, links show their text, and no escape sequence reaches your
  terminal.
- **Add a feed without leaving the TUI** — `+` opens a modal, writes the entry to
  `config.toml`, and the daemon picks it up immediately instead of waiting for the next
  poll.
- **Read tracking** — unread by default, `r` toggles, remembered across sessions.
- **Filtering** — by source (`Enter`), by text (`/`), or unread-only (`u`).
- **New-item highlights** — sources that just received items flash in the sidebar.
- **Four themes** — `dark`, `light`, `90s`, `neon`, switchable at runtime with `T`. Each
  paints its own background, so it looks the same whatever your terminal's colors.

| `light` | `90s` | `neon` |
|---|---|---|
| ![light theme](docs/assets/screenshots/ma-veille-light.svg) | ![90s theme](docs/assets/screenshots/ma-veille-90s.svg) | ![neon theme](docs/assets/screenshots/ma-veille-neon.svg) |

## Supported systems

| System | Status |
|---|---|
| **macOS** | Supported |
| **Linux** | Experimental |
| **Windows** | Not supported (planned) |

On Linux, the automated tests pass, but there is no package, and nothing starts the daemon at
login.

## Requirements

- macOS — the Homebrew watcher uses FSEvents, and paths live under `~/Library`
- [Homebrew](https://brew.sh), to install ma-veille and for the Homebrew integration; the RSS
  side works without the integration enabled

## Install

```sh
brew tap antoinejt/ma-veille
brew trust --formula antoinejt/ma-veille/ma-veille
brew install ma-veille
brew services start ma-veille
```

`brew trust` lets Homebrew load this formula, which comes from a tap outside its own. The formula builds from source, puts `ma-veille` and `ma-veille-daemon` on your `PATH`, and
`brew services` runs the daemon at login. Then run:

```sh
ma-veille
```

See [docs/installation.md](docs/installation.md) for the config file, logs and upgrades.

## Development

Building from a clone needs a Rust toolchain ([rustup](https://rustup.rs)):

```sh
cargo run --bin ma-veille-daemon   # the background daemon
cargo run --bin ma-veille          # the TUI
cargo test
```

The screenshots in this README are drawn from the TUI's own render buffer, with sample
data. After changing what the TUI draws, redraw them; the release check fails until then:

```sh
cargo run --example screenshots            # redraw docs/assets/screenshots/*.svg
cargo run --example screenshots -- --check # do they still match the TUI?
```

The CI checks every pull request on macOS: format, clippy, tests, screenshots, licenses and
advisories. Commit subjects follow [Conventional Commits](https://www.conventionalcommits.org):
each one becomes a line of the release notes.

## Configuration

`~/Library/Application Support/ma-veille/config.toml` — copy `config.toml.example` to get
started.

```toml
[app]
poll_interval_secs = 300
show_read          = false
theme              = "dark"

[brew]
enabled = true

[[feeds]]
name    = "This Week in Rust"
url     = "https://this-week-in-rust.org/rss.xml"
enabled = true
```

Full reference: [docs/configuration.md](docs/configuration.md).

## Keybindings

| Key | Action |
|-----|--------|
| `j` / `k` | Move selection |
| `Tab` | Cycle focus between panels |
| `Enter` | Open item URL / filter by source |
| `o` | Open item URL in the browser |
| `r` | Toggle read / unread |
| `u` | Toggle unread-only |
| `h` | Hide / show a source |
| `+` | Add a feed |
| `/` | Text filter |
| `d` | Relative / absolute dates |
| `T` | Cycle themes |
| `?` | Help overlay |
| `q` | Quit |

Full list: [docs/keybindings.md](docs/keybindings.md).

## How it works

Two binaries sharing one library, talking only through SQLite — no IPC, no sockets.

```
brew update        →  FSEvents on formula_names.txt  →  brew.rs  →  SQLite
RSS feeds          →  periodic fetch                 →  rss.rs   →  SQLite
config.toml write  →  FSEvents on config.toml        →  daemon   →  immediate poll
                                                                        ↓
                                                                    ma-veille
                                                                 (polls every 5s)
```

`ma-veille-daemon` writes; `ma-veille` reads and only ever writes back read status.

More detail: [docs/architecture.md](docs/architecture.md).

## Documentation

- [Features](docs/features.md) — what the app does, panel by panel
- [Architecture](docs/architecture.md) — concurrency model and data flow
- [Configuration](docs/configuration.md) — every `config.toml` key
- [Keybindings](docs/keybindings.md) — all shortcuts
- [Themes](docs/themes.md) — the four palettes, with screenshots
- [Installation](docs/installation.md) — setup, uninstall, daemon management

## License

ma-veille is free software, licensed under the **GNU General Public License v3.0 or
later** (`GPL-3.0-or-later`). See [COPYING](COPYING) for the full text.

Licenses of every third-party crate linked into the binaries are listed in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

The GPLv3-or-later logo is by José Obed and is in the public domain.
