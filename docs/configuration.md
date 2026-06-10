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

## Notes

- GitHub releases provide native Atom feeds at `https://github.com/<user>/<repo>/releases.atom` — these work as regular `[[feeds]]` entries without any special configuration.
- YouTube channels expose Atom feeds at `https://www.youtube.com/feeds/videos.xml?channel_id=<ID>` — also usable as feeds.
- The config file is read at daemon startup. Changes require restarting the daemon (`./setup.sh install` re-installs and restarts it).
