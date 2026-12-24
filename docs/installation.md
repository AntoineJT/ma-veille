# Installation

## Requirements

- macOS (the Homebrew watcher uses FSEvents)
- [Homebrew](https://brew.sh) — to install ma-veille, and for the Homebrew integration. Homebrew 7 is supported, and Homebrew 6 still is for now.

## Install

Installed ma-veille 0.2.0 or earlier with `./setup.sh`? Do the steps in [Moving from `setup.sh`](#moving-from-setupsh) first, or two daemons will run.

```sh
brew tap antoinejt/ma-veille
brew trust --formula antoinejt/ma-veille/ma-veille
brew install ma-veille
brew services start ma-veille
```

Homebrew loads formulae from a tap outside its own only once you trust them: `brew trust` trusts this formula alone, not the whole tap. The formula builds both binaries from source (Homebrew installs Rust for the build), puts `ma-veille` and `ma-veille-daemon` on your `PATH`, and `brew services` registers the daemon as a launchd agent that starts at login.

To install the latest commit of `main` instead of the latest release, use `brew install --HEAD ma-veille`.

### With a Brewfile

If you manage Homebrew with a `Brewfile` and `brew bundle`, add:

```ruby
tap "antoinejt/ma-veille"
brew "antoinejt/ma-veille/ma-veille", trusted: true, restart_service: :changed
```

`trusted: true` does what `brew trust` does above. It needs the formula's full name, with its tap: on `brew "ma-veille"` it is ignored without a warning, and the install fails as untrusted. To keep the short name, trust the tap instead, which trusts every formula in it: `tap "antoinejt/ma-veille", trusted: true`. `restart_service: :changed` starts the daemon when `brew bundle` installs ma-veille, and restarts it when an upgrade changes it, so the new version runs. Add `start_service: true` as well to have `brew bundle` start it again whenever it finds it stopped.

## Configure

ma-veille runs without a config file. Add RSS feeds from the TUI with `+`: the feed is written to `config.toml`, which is created if needed.

Removing or disabling a feed, and the other settings, are done by editing `config.toml`. If you have none yet, you can start from the commented example that ships with the formula — `cp -n` leaves an existing `config.toml`, and the feeds added with `+`, untouched:

```sh
mkdir -p ~/Library/Application\ Support/ma-veille
cp -n "$(brew --prefix)/share/ma-veille/config.toml.example" \
  ~/Library/Application\ Support/ma-veille/config.toml
$EDITOR ~/Library/Application\ Support/ma-veille/config.toml
```

The daemon picks up feed changes on its own; see [configuration.md](configuration.md) for the settings that need a restart.

## Running the TUI

```sh
ma-veille
```

## Managing the daemon

```sh
brew services info ma-veille      # status
brew services restart ma-veille   # after changing a setting read at startup
brew services stop ma-veille      # stop, and don't start at login
```

## Viewing daemon logs

```sh
tail -f "$(brew --prefix)/var/log/ma-veille-daemon.log"
```

## Upgrade

```sh
brew upgrade ma-veille
brew services restart ma-veille
```

## Uninstall

```sh
brew services stop ma-veille
brew uninstall ma-veille
brew untap antoinejt/ma-veille
```

The config file and database at `~/Library/Application Support/ma-veille/` are preserved.

## Moving from `setup.sh`

Versions up to 0.2.0 were installed with `./setup.sh`, which put the binaries in `~/.local/bin` and registered its own launchd agent. Remove both before starting the Homebrew service, or two daemons will write to the same database:

```sh
launchctl bootout "gui/$(id -u)" ~/Library/LaunchAgents/com.antoinejt.ma-veille-daemon.plist
rm ~/Library/LaunchAgents/com.antoinejt.ma-veille-daemon.plist
rm ~/.local/bin/ma-veille ~/.local/bin/ma-veille-daemon
```

If you ran `setup.sh` with a custom `PREFIX`, remove the binaries from `$PREFIX/bin` instead; `which -a ma-veille ma-veille-daemon` lists every copy on your `PATH`.

Your config and database stay where they are and are reused as is.

## Trying the latest changes

Each change merged into `main` is built for macOS (Apple silicon) and Linux (x86-64), and kept for 30 days. Signed in to GitHub, open the latest run of [CI & Release](https://github.com/AntoineJT/ma-veille/actions/workflows/ci.yml?query=branch%3Amain) and download the file for your system under "Artifacts". It holds both programs, to run from any folder:

```sh
unzip ma-veille-macos-arm64.zip
tar -xzf ma-veille-*.tar.gz
xattr -dr com.apple.quarantine ma-veille-*/   # macOS only
cd ma-veille-*/
./ma-veille-daemon &
./ma-veille
```

These programs are not signed: `xattr` tells macOS to run them anyway. They use the same config and database as an installed copy, so stop its daemon first: `brew services stop ma-veille`.

On Linux, the config file goes in `~/.config/ma-veille/`; create that folder before starting the daemon. OpenSSL 3 is needed.

## Building from source

For development, see the commands in the [README](../README.md) — `cargo run --bin ma-veille-daemon` and `cargo run --bin ma-veille` use the same config and database as an installed copy.
