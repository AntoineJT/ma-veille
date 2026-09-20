# Configuration

Config file location: `~/Library/Application Support/ma-veille/config.toml`

See `config.toml.example` at the repo root for a ready-to-copy template.

## `[app]`

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `poll_interval_secs` | integer | `300` | How often the daemon fetches RSS feeds (seconds) |
| `show_read` | boolean | `false` | Whether to show already-read items on startup |
| `theme` | string | `"dark"` | UI color theme — see [Themes](themes.md) |

## `[brew]`

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `enabled` | boolean | `true` | Whether the Homebrew watcher is active |

## `[[feeds]]`

Repeat this section for each RSS/Atom feed.

| Key | Type | Required | Description |
|-----|------|----------|-------------|
| `name` | string | yes | Display name shown in the sidebar |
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
| `[[feeds]]` added, removed, or `enabled` toggled | Picked up automatically. Newly added feeds are polled immediately rather than waiting for the next interval. |
| `poll_interval_secs` | Read once at daemon startup — restart the daemon. |
| `brew.enabled` | Read once at daemon startup — restart the daemon. |
| `show_read`, `theme` | Read by the TUI at startup — restart `ma-veille`; the daemon is not involved. |

Restart the daemon with `./setup.sh install`, which rebuilds, re-installs and reloads the
launchd agent.

> **Known limitation** — if the daemon starts with **no enabled feeds**, the RSS poller is
> never spawned, and feeds added afterwards are not polled until the daemon is restarted.
> This is the state after a fresh install, because `config.toml.example` ships every
> `[[feeds]]` block commented out. It affects feeds added through the `+` modal in the TUI
> too: the entry is written to `config.toml` and the modal confirms it, but nothing fetches
> it until the daemon restarts.

## Notes

- GitHub releases provide native Atom feeds at `https://github.com/<user>/<repo>/releases.atom` — these work as regular `[[feeds]]` entries without any special configuration.
- YouTube channels expose Atom feeds at `https://www.youtube.com/feeds/videos.xml?channel_id=<ID>` — also usable as feeds.
