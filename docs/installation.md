# Installation

## Requirements

- macOS (the Homebrew watcher uses FSEvents)
- Rust toolchain (`rustup`)
- Homebrew 7, or Homebrew 6 (still supported for now), for the brew integration; the RSS-only mode works without it

## Install

```sh
# 1. Clone and enter the repo
git clone https://github.com/AntoineJT/ma-veille.git
cd ma-veille

# 2. Copy and edit the config
mkdir -p ~/Library/Application\ Support/ma-veille
cp config.toml.example ~/Library/Application\ Support/ma-veille/config.toml
$EDITOR ~/Library/Application\ Support/ma-veille/config.toml

# 3. Build and install
./setup.sh
```

`setup.sh` builds the release binaries, copies them to `~/.local/bin/`, registers the daemon as a launchd agent (auto-start at login), and starts it immediately.

If `~/.local/bin` is not in your `PATH`, the script prints the exact line to add to your shell profile.

## Custom install prefix

```sh
PREFIX=/usr/local ./setup.sh
```

## Running the TUI

```sh
ma-veille
```

## Viewing daemon logs

```sh
./setup.sh logs
# or directly:
tail -f /tmp/ma-veille-daemon.err
```

## Uninstall

```sh
./setup.sh uninstall
```

This stops the daemon, removes the launchd agent and the binaries. The config file and database at `~/Library/Application Support/ma-veille/` are preserved.

## Manual daemon management

```sh
# Stop
launchctl bootout "gui/$(id -u)" ~/Library/LaunchAgents/com.antoinejt.ma-veille-daemon.plist

# Start
launchctl bootstrap "gui/$(id -u)" ~/Library/LaunchAgents/com.antoinejt.ma-veille-daemon.plist
```
