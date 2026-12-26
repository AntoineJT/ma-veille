# ma-veille

[![Latest release](https://img.shields.io/github/v/release/AntoineJT/ma-veille)](https://github.com/AntoineJT/ma-veille/releases)
[![SonarQube Cloud quality gate](https://sonarcloud.io/api/project_badges/measure?project=AntoineJT_ma-veille&metric=alert_status)](https://sonarcloud.io/summary/overall?id=AntoineJT_ma-veille)
[![Test coverage](https://sonarcloud.io/api/project_badges/measure?project=AntoineJT_ma-veille&metric=coverage)](https://sonarcloud.io/component_measures?id=AntoineJT_ma-veille&metric=coverage)
[![Rust 1.91 or later](https://img.shields.io/badge/rust-1.91%2B-orange)](Cargo.toml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](COPYING)

Follow your RSS feeds and the new Homebrew packages from your terminal. A small program
collects them in the background, and you browse them with the keyboard.

No account, no cloud, no sync: everything stays on your machine.

![ma-veille in the dark theme: sources, items and the detail of a This Week in Rust issue](docs/assets/screenshots/ma-veille-dark.svg)

## Install

With [Homebrew](https://brew.sh), on macOS:

```sh
brew tap antoinejt/ma-veille
brew trust --formula antoinejt/ma-veille/ma-veille   # allow this formula, from outside Homebrew's own
brew install ma-veille
brew services start ma-veille                        # collect in the background, now and at each login
```

Then run `ma-veille`, and press `+` to add your first feed, for example
`https://this-week-in-rust.org/rss.xml`.

[Installation](docs/installation.md) covers Brewfiles, logs, upgrades and uninstalling.

### Supported systems

| System | Status |
|---|---|
| **macOS** | Supported |
| **Linux** | Experimental: the automated tests pass, but you [download it](docs/installation.md) or [build it](#development), and start the background program yourself. On [NixOS](docs/installation.md), it starts by itself |
| **Windows** | Experimental: you [download it](docs/installation.md), and start the background program yourself |

## Features

- **Any RSS or Atom feed**, including GitHub releases, YouTube channels and lobste.rs tags.
- **New Homebrew packages**, with their description, version and license, each time
  `brew update` runs.
- **Read and unread**, remembered from one session to the next.
- **Filters** by source, by text, or on unread items only.
- **Summaries as clean text**, with their paragraphs, lists and tables.
- **Four [themes](docs/themes.md)**, switched with `T`: `dark` above, and the three below.

| `light` | `90s` | `neon` |
|---|---|---|
| ![light theme](docs/assets/screenshots/ma-veille-light.svg) | ![90s theme](docs/assets/screenshots/ma-veille-90s.svg) | ![neon theme](docs/assets/screenshots/ma-veille-neon.svg) |

[Features](docs/features.md) describes each panel in detail.

## Keys

| Key | Action |
|-----|--------|
| `j` / `k` | Move down / up |
| `Tab` | Next panel |
| `Enter` | Open the item in the browser, or filter on the source |
| `r` | Mark as read / unread |
| `/` | Filter by text |
| `+` | Add a feed |
| `f` | Manage your feeds: add, remove, pause |
| `?` | Every other key |

They are also listed in [Keybindings](docs/keybindings.md).

## Configuration

Feeds added with `+` are saved in `config.toml`, in `~/Library/Application Support/ma-veille/`
on macOS and `~/.config/ma-veille/` on Linux. Remove or pause them with `f`, or edit that file,
which also holds the settings, such as the default theme:

```toml
[app]
theme = "light"

[[feeds]]
name    = "This Week in Rust"
url     = "https://this-week-in-rust.org/rss.xml"
enabled = true
```

Changes to the feeds show within seconds. [Configuration](docs/configuration.md) lists every
setting.

## How it works

Two programs that share a local database and `config.toml`: either can be stopped or upgraded
without the other.

```mermaid
flowchart LR
    feeds["RSS / Atom feeds"]
    brew["Homebrew's package lists"]
    config["config.toml"]
    daemon["ma-veille-daemon<br/>in the background"]
    db[("Your items")]
    tui["ma-veille<br/>in the terminal"]

    feeds -->|"fetched regularly"| daemon
    brew -->|"new packages"| daemon
    config -->|"your feeds"| daemon
    daemon --> db
    db <-->|"shown, marked as read"| tui
    tui -->|"feeds added, removed, paused"| config
```

[Architecture](docs/architecture.md) explains how each part works, and why.

## Development

You can contribute from Linux, macOS or Windows. Building from a clone needs
[Rust](https://rustup.rs) and, on Linux, a C compiler, `pkg-config` and
OpenSSL's headers (`build-essential pkg-config libssl-dev` on Debian and Ubuntu):

```sh
cargo run --bin ma-veille-daemon   # the background program
cargo run --bin ma-veille          # the terminal UI
mise install                       # the tools the checks need (mise.jdx.dev)
lefthook install                   # check each commit as you make it
cargo xtask check                  # everything the CI checks that your machine can run
cargo xtask screenshots            # redraw this page's screenshots, after changing the UI
```

Every pull request is checked on Linux, macOS and Windows: format, lints, tests, screenshots, licenses
and known vulnerabilities. Commit subjects follow
[Conventional Commits](https://www.conventionalcommits.org): each one can become a line of the
release notes.

## License

<a href="COPYING"><img src="docs/assets/gplv3-or-later.png" alt="License: GPL-3.0-or-later" width="150" height="63"></a>

ma-veille is free software, under the **GNU General Public License v3.0 or later**
([COPYING](COPYING)). [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) lists the licenses of the
libraries it includes.

The GPLv3-or-later logo is by José Obed and is in the public domain.
