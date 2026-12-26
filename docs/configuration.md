# Configuration

Config file location: `~/Library/Application Support/ma-veille/config.toml` on macOS, `~/.config/ma-veille/config.toml` on Linux, `%APPDATA%\ma-veille\config\config.toml` on Windows.

To keep the config file and the database together in another folder, give its full path in the environment variable `MA_VEILLE_HOME`. Both programs must be started with it, or they would not share the same files:

```sh
export MA_VEILLE_HOME="$HOME/ma-veille-test"
ma-veille-daemon 2> daemon.log &
ma-veille
```

A daemon started by `brew services` does not see a variable set in your terminal: it keeps the usual folder.

See `config.toml.example` at the repo root for a ready-to-copy template.

## `[app]`

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `poll_interval_secs` | integer | `300` | How often the background program (the *daemon*) fetches RSS feeds (seconds). Values below 60 are raised to 60, with a line in the daemon log. |
| `show_read` | boolean | `false` | Whether to show already-read items on startup |
| `theme` | string | `"dark"` | UI color theme, updated when you quit after choosing another with `T` — see [Themes](themes.md) |
| `terminal_background` | string | `"auto"` | `"auto"` lets the themes that suit your terminal's background use it instead of theirs; `"dark"` or `"light"` says what it is, without detecting it; `"off"` keeps every theme on its own — see [Your terminal's background](themes.md#your-terminals-background) |
| `backgrounds` | table | empty | The background of a theme, whatever `terminal_background` says: `"terminal"` or `"own"`, as in `neon = "terminal"` under `[app.backgrounds]`. Written when you quit after pressing `b` |

## `[brew]`

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `enabled` | boolean | `true` | Whether the Homebrew watcher is active |

If you moved Homebrew's cache with the `HOMEBREW_CACHE` environment variable, start the daemon with the same variable: `brew services` does not pass it on.

## `[[feeds]]`

Repeat this section for each RSS/Atom feed. Feeds can also be added, removed and paused from the TUI (`f`), which keeps the comments of the file.

| Key | Type | Required | Description |
|-----|------|----------|-------------|
| `name` | string | yes | Display name shown in the sidebar. Items are stored under this name: renaming a feed starts a new source, and the old name's items are no longer shown |
| `url` | string | yes | URL of the RSS or Atom feed |
| `enabled` | boolean | `true` | Set to `false` to disable without removing |

### Example

```toml
[app]
poll_interval_secs = 300
show_read = false
theme = "dark"

[brew]
enabled = true

[[feeds]]
name    = "This Week in Rust"
url     = "https://this-week-in-rust.org/rss.xml"
enabled = true

[[feeds]]
name    = "Hacker News"
url     = "https://hnrss.org/frontpage"
enabled = true
```

## When changes take effect

The daemon watches `config.toml` and reloads it on every write, but only the feed list is
re-read at runtime:

| Change | Effect |
|--------|--------|
| `[[feeds]]` added, removed, or `enabled` toggled | Picked up automatically. Newly added feeds are polled immediately rather than waiting for the next interval. A removed feed disappears from the TUI within 5 seconds; its items stay in the database. |
| `poll_interval_secs` | Read once at daemon startup — restart the daemon. |
| `brew.enabled` | Read once at daemon startup — restart the daemon. |
| `show_read`, `theme`, `terminal_background`, `backgrounds` | Read by the TUI at startup — restart `ma-veille`; the daemon is not involved. |

Restart the daemon with `brew services restart ma-veille`, or on NixOS with `systemctl --user restart ma-veille-daemon`. Elsewhere, stop it and start it again: see [Linux and Windows](installation.md#linux-and-windows).

When `config.toml` has a mistake, the daemon log says so: start `ma-veille` to see where it is.
A running daemon keeps the feeds it had; one that is starting waits for the file to be
repaired.

## Notes

- GitHub releases provide native Atom feeds at `https://github.com/<user>/<repo>/releases.atom` — these work as regular `[[feeds]]` entries without any special configuration.
- YouTube channels expose Atom feeds at `https://www.youtube.com/feeds/videos.xml?channel_id=<ID>` — also usable as feeds.
