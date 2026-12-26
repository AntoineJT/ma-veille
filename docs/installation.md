# Installation

The steps below are for macOS. See [Linux and Windows](#linux-and-windows) for the other systems.

## Requirements

- macOS
- [Homebrew](https://brew.sh) — to install ma-veille, and for the Homebrew integration. Homebrew 7 is supported, and Homebrew 6 still is for now.

## Install

Installed ma-veille 0.2.0 or earlier with `./setup.sh`? Do the steps in [Moving from `setup.sh`](#moving-from-setupsh) first, or two background programs (*daemons*) will run.

```sh
brew tap antoinejt/ma-veille
brew trust --formula antoinejt/ma-veille/ma-veille
brew install ma-veille
brew services start ma-veille
```

Homebrew loads formulae from a tap outside its own only once you trust them: `brew trust` trusts this formula alone, not the whole tap. The formula builds both binaries from source (Homebrew installs Rust for the build), puts `ma-veille` and `ma-veille-daemon` on your `PATH`, and `brew services` registers the daemon, the program that collects news in the background, as a launchd agent that starts at login.

To install the latest commit of `main` instead of the latest release, use `brew install --HEAD ma-veille`.

### With a Brewfile

If you manage Homebrew with a `Brewfile` and `brew bundle`, add:

```ruby
tap "antoinejt/ma-veille"
brew "antoinejt/ma-veille/ma-veille", trusted: true, restart_service: :changed
```

`trusted: true` does what `brew trust` does above. It needs the formula's full name, with its tap: on `brew "ma-veille"` it is ignored without a warning, and the install fails as untrusted. To keep the short name, trust the tap instead, which trusts every formula in it: `tap "antoinejt/ma-veille", trusted: true`. `restart_service: :changed` starts the daemon when `brew bundle` installs ma-veille, and restarts it when an upgrade changes it, so the new version runs. Add `start_service: true` as well to have `brew bundle` start it again whenever it finds it stopped.

## Configure

ma-veille runs without a config file. Add RSS feeds from the TUI with `+`, and remove or pause them with `f`: they are written to `config.toml`, which is created if needed.

The other settings are changed by editing `config.toml`. If you have none yet, you can start from the commented example that ships with the formula — `cp -n` leaves an existing `config.toml`, and the feeds added with `+`, untouched:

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

## Linux and Windows

Both are experimental: the programs are built and tested automatically, but few people have used them. There is no installer, and nothing starts the background program (the *daemon*) when you sign in. Each release since 0.5.0 comes with the programs, under "Assets" on the [latest release](https://github.com/AntoineJT/ma-veille/releases/latest); an `INSTALL.txt` in the archive repeats these steps.

### Linux

You need an x86-64 system at least as recent as Ubuntu 24.04, with OpenSSL 3. Download the file ending in `experimental-linux-x86_64.tar.gz`, then from its folder, with the version you downloaded:

```sh
tar -xzf ma-veille-X.Y.Z-experimental-linux-x86_64.tar.gz
cd ma-veille-X.Y.Z-experimental-linux-x86_64/
nohup ./ma-veille-daemon > /dev/null 2> daemon.log &
./ma-veille
```

The daemon keeps running after you quit `ma-veille` and close the terminal, until you restart the computer. To stop it: `pkill -f ma-veille-daemon`. The config file goes in `~/.config/ma-veille/`, and the database in `~/.local/share/ma-veille/`.

### NixOS

The downloaded programs do not start on NixOS ("Could not start dynamically linked executable"). On NixOS 26.05 or later, add ma-veille to your system's configuration instead. If it is a flake:

```nix
{
  inputs.ma-veille.url = "github:AntoineJT/ma-veille/stable";

  outputs = { nixpkgs, ma-veille, ... }: {
    nixosConfigurations.my-computer = nixpkgs.lib.nixosSystem {
      modules = [
        ./configuration.nix
        ma-veille.nixosModules.default
        { services.ma-veille.enable = true; }
      ];
    };
  };
}
```

Without a flake, in `configuration.nix`, where `imports` may already list other files:

```nix
{
  imports = [
    (builtins.getFlake "github:AntoineJT/ma-veille/stable").nixosModules.default
  ];
  services.ma-veille.enable = true;
  nix.settings.experimental-features = [ "nix-command" "flakes" ];
}
```

The last line lets Nix read ma-veille, which is itself a flake. It only applies once the system is rebuilt, so the first time, run:

```sh
sudo env NIX_CONFIG="extra-experimental-features = flakes" nixos-rebuild switch
```

After `nixos-rebuild switch`, `ma-veille` is installed and its daemon runs, now and each time you log in. Its log: `journalctl --user -u ma-veille-daemon`.

To update, `nix flake update ma-veille` if your configuration is a flake, then `nixos-rebuild switch`, which is enough without one. To uninstall, remove these lines, then `nixos-rebuild switch`.

With Nix on another Linux system, install the programs alone, and start the daemon yourself:

```sh
nix --extra-experimental-features 'nix-command flakes' profile add github:AntoineJT/ma-veille/stable
nohup ma-veille-daemon > /dev/null 2> daemon.log &
ma-veille
```

To update, stop the daemon with `pkill -f ma-veille-daemon`, run the first command again with `upgrade ma-veille` instead of `add` and the address, then start the daemon. To uninstall, stop it, then use `remove ma-veille`.

`stable` is the latest release. It starts with the one after 0.6.0; until then, or to try the latest changes, write `main` instead. The config and the database are in the same folders as on [Linux](#linux), and stay there when you uninstall.

### Windows

Homebrew does not exist on Windows, so only RSS feeds are collected.

1. Download the file ending in `experimental-windows-x86_64.zip`.
2. Extract it, and open the folder in Windows Terminal (right-click, "Open in Terminal").
3. Start the daemon, then the app:

   ```powershell
   Start-Process -WindowStyle Hidden .\ma-veille-daemon.exe -RedirectStandardError daemon.log
   .\ma-veille.exe
   ```

The programs are not signed, so Windows may show "Windows protected your PC": choose "More info", then "Run anyway".

The daemon keeps running after you quit `ma-veille`, until you sign out. To stop it: `Stop-Process -Name ma-veille-daemon`. What it did is in `daemon.log`.

The config file goes in `%APPDATA%\ma-veille\config\`, and the database in `%LOCALAPPDATA%\ma-veille\data\`. To uninstall, stop the daemon, then delete these two `ma-veille` folders and the one you extracted.

## Trying the latest changes

After a merge into `main`, both programs are built for macOS (Apple silicon), Linux (x86-64) and Windows (x86-64), and kept for 30 days. They use the same config and database as an installed copy, so stop its daemon first: `brew services stop ma-veille`. To try them apart instead, with their own feeds and items, [give them another folder](configuration.md).

With [GitHub's command line](https://cli.github.com), signed in, download the latest ones that passed every check into a new folder, and run them from there. On Linux, replace `ma-veille-macos-arm64` with `ma-veille-linux-x86_64`:

```sh
cd "$(mktemp -d)"
run=$(gh run list --repo AntoineJT/ma-veille --workflow ci.yml --branch main --event push \
  --status success --limit 1 --json databaseId --jq '.[0].databaseId')
gh run download "$run" --repo AntoineJT/ma-veille --name ma-veille-macos-arm64
tar -xzf ma-veille-*.tar.gz
cd ma-veille-*/
./ma-veille-daemon 2> daemon.log &
./ma-veille
```

The daemon keeps running after you quit `ma-veille`. Stop it from the same terminal with `kill $!`, then start the installed one again: `brew services start ma-veille`.

You can also download them with your browser, under "Artifacts" on a [run of `main` that passed](https://github.com/AntoineJT/ma-veille/actions/workflows/ci.yml?query=branch%3Amain+event%3Apush+is%3Asuccess). macOS then blocks the programs, as they are not registered with Apple: run `xattr -dr com.apple.quarantine .` in their folder to allow them.

On Windows, download them that way, signed in to GitHub, then follow [the steps for a release](#windows) from the second one.

## Building from source

For development, see the commands in the [README](../README.md) — `cargo run --bin ma-veille-daemon` and `cargo run --bin ma-veille` use the same config and database as an installed copy.
