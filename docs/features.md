# Functional Specification

## Purpose

`ma-veille` is a personal tech-watch aggregator for the terminal. It collects updates from RSS/Atom feeds and Homebrew, stores them locally, and lets you browse them in a keyboard-driven TUI.

---

## Sources

### RSS / Atom feeds
Any RSS 2.0 or Atom feed URL. Each feed has a name and can be enabled or disabled individually without removing it from the config.

Useful feed types beyond blogs:
- GitHub releases: `https://github.com/<user>/<repo>/releases.atom`
- YouTube channels: `https://www.youtube.com/feeds/videos.xml?channel_id=<ID>`
- lobste.rs by tag: `https://lobste.rs/t/rust.rss`

### Homebrew (built-in)
Detects new formulae and casks when `brew update` runs. Items include description, version, license, homepage and dependencies sourced from the local Homebrew cache — no network request needed. The detail panel shows this metadata when you select a Homebrew item. Metadata is also refreshed for existing items when the daemon starts and on every `brew update`, so descriptions and versions stay current.

Both cache formats are supported: Homebrew 7's `internal/packages.<bottle_tag>.jws.json`, and — for now — the `formula.jws.json` / `cask.jws.json` pair written by Homebrew 6. If neither can be read, new items still appear without a description, and the daemon logs a `[brew]` warning.

---

## Interface

Three-panel layout:

```
┌─ Sources ──────┬─ Items ───────────────────────────────┬─ Detail ──────────────────┐
│ ► All (5/12)   │ ● This Week in Rust     2h ago        │ Title: ...                │
│                │   Announcing Rust 1.82  yesterday     │ Source: ...               │
│ ─ Feeds ─────  │                                       │ Date: ...                 │
│   This Week... │ ● Homebrew              3h ago        │ URL: ...                  │
│ · The Register │   New formula: uv                     │                           │
│                │                                       │ Description text...       │
│ ─ Built-in ──  │                                       │                           │
│ ⌘ Homebrew     │                                       │                           │
└────────────────┴───────────────────────────────────────┴───────────────────────────┘
```

Focus cycles between panels with `Tab`. The active panel has a colored border.

A status bar on the bottom row lists the main keys. When the terminal is too narrow for all of them, whole hints are dropped, least important first (`[d] Dates`, `[T] Theme`, `[h] Hide`, `[u] Unread`, `[r] Read`, `[+] Add feed`, …); `[?] Help` and `[q] Quit` are always shown, and the help overlay lists every key.

### Sources panel

Lists all sources grouped into two sections:
- **─ Feeds** — RSS/Atom sources
- **─ Built-in** — Homebrew and any future non-RSS sources, prefixed with `⌘`

Section headers are display-only; navigation (`j`/`k`) skips over them automatically.

Each entry shows `name (unread/total)`. Names longer than 13 characters are truncated with `…`.

**Visual states** (priority order, highest first):
1. **Highlight** — source recently received new items: bold, unread-dot color
2. **Active filter** — currently filtered source: bold, `►` prefix, border color
3. **Hidden** — source excluded from items list: dimmed, `·` prefix
4. **Default** — normal display

The `All` entry follows the same active/default logic: it shows the active style when no source filter is set.

### Items panel

Shows items from the active source filter (or all visible sources if none). Unread items are displayed in bold with a colored dot. Read items are dimmed. Homebrew items use the brew accent color for the source name column.

Dates can be shown as relative ("just now", "45m ago", "3h ago", "yesterday", "5d ago") or absolute (`YYYY-MM-DD`). Dates older than 7 days always show as absolute.

### Detail panel

Shows full metadata for the selected item: title, source type (RSS / Homebrew), date, URL, and summary. The panel is scrollable with `j`/`k` when it has focus.

For Homebrew items, the summary contains: description, version, license (formulas only), homepage, and dependencies (formulas only).

For RSS items, the summary is the item's `<description>` field stripped of HTML. Some feeds (e.g. the official HN RSS) provide very little content in that field.

---

## Features

### Reading & tracking

- Items arrive as unread. Press `r` to toggle read/unread on the selected item. The change is written to the DB immediately and persists across restarts.
- Press `u` to toggle between showing all items and unread-only. This is **session-only** — the default on next launch is controlled by `show_read` in `config.toml`.

### Source filtering

Press `Enter` on a source in the Sources panel to filter the item list to that source. The active source is marked with `►`. Press `Enter` on `All` to clear the filter.

Filtering is applied in-memory — all items are always loaded from the DB and filtered client-side. This ensures sidebar counts remain accurate for all sources at all times, even when a filter is active.

### Hiding sources

Press `h` on a source to hide it. Hidden sources are excluded from the items list but remain visible in the sidebar (dimmed, `·` prefix).

**Interaction with the active filter:** if you hide the source that is currently the active filter, the filter is automatically reset to `All` — otherwise the items panel would be empty with no way to notice why.

**Highlight still applies to hidden sources**: a hidden source can still receive the highlight notification if new items arrive for it. The highlight overrides the dimmed style, so you always see when something new is available even for hidden sources.

**Selecting a hidden source** via `Enter` automatically unhides it before applying the filter. The intent of selecting a source is to view its items, so hiding would conflict.

Hidden state is **session-only** — not persisted across restarts.

### Adding a feed

Press `+` anywhere in the TUI to open the Add Feed modal.

The modal has two fields:
- **URL** — the RSS/Atom feed URL (required)
- **Name** — display name shown in the sidebar; auto-suggested from the URL domain when you press `Tab` from the URL field

`Tab` switches between fields. `Enter` on the URL field moves to the Name field; `Enter` on the Name field confirms. `Esc` cancels at any time.

On confirmation:
1. The feed is appended as a new `[[feeds]]` entry to `config.toml` — **persisted immediately**.
2. A confirmation message ("✓ added") is shown in the modal. From then on the modal ignores every key except `Esc`, which closes it — a second `Enter` cannot add the feed twice.
3. The daemon's config file watcher detects the change and polls the new feed immediately (without waiting for the next scheduled interval).
4. The modal closes automatically on the next DbPoll (within 5 seconds).

Items appear as soon as the daemon has fetched them and the TUI's next DbPoll has run.

A regular DbPoll that arrives while the user is still typing (before confirmation) does **not** close the modal — only a DbPoll after the confirmation status is set does.

### Highlight on new items

When the daemon writes new items to the database, the TUI detects which sources gained items at the next DbPoll (every 5 seconds) and highlights them in the sidebar for 1.5 seconds.

The first DB load at startup is excluded from highlight detection — items already in the database before the TUI launched are not treated as new.

### Text filter

Press `/` to open a text filter input (shown in the Items panel title). Only items whose title contains the typed string (case-insensitive) are shown. The filter combines with the active source filter. `Enter` closes the input and keeps the filter applied — it stays shown in the Items title (`Items / <text>`) so a shortened list is never unexplained. `Esc` clears the filter, whether the input is open or the filter was already confirmed.

### Themes

Four themes available: `dark`, `light`, `90s`, `neon`. Press `T` to cycle through them at runtime without restarting. Set the default with `theme` in `config.toml`. See [themes.md](themes.md).

### Help overlay

Press `?` to open an overlay listing all keybindings grouped by category. Its title shows the running version (`Help — ma-veille <version>`). All other keys are inactive while the overlay is open, except `Ctrl+C`, which quits from any mode. Press `?` or `Esc` to close it.

The overlay needs 35 rows. On a shorter terminal (80×24 is the smallest supported size) it scrolls: `j`/`k` or `↓`/`↑` move through it, and its bottom border shows `↓ more`, `↑↓ more` or `↑ more` to tell which way there is more. Scrolling stops at the last line, and the overlay always reopens at the top.

### Relative / absolute dates

Press `d` to toggle between relative dates ("2h ago", "yesterday") and absolute dates (`2026-06-10`). Dates older than 7 days always show as absolute even in relative mode. Session-only.

---

## Feature interactions summary

| Trigger | Effect |
|---------|--------|
| Hide active-filter source (`h`) | Filter reset to All |
| Select hidden source (`Enter`) | Source unhidden, then filtered |
| New items arrive for hidden source | Highlight still shows (overrides dimmed style) |
| Source has both active filter and new-items highlight | Highlight style wins (highest priority) |
| Navigation `j`/`k` in Sources panel | Skips over section headers |
| `u` toggle | Reloads items from DB immediately; session-only |
| `d` toggle | Changes date display immediately; session-only |
| Add feed (`+` → confirm) | Persisted to config.toml; daemon config watcher detects change and polls immediately; modal ignores input except `Esc` and closes on next DbPoll |
| Text filter confirmed (`Enter`) | Stays applied and shown in the Items title until `Esc` |
| Item list emptied (filter, `u`, hiding), then refilled | Selection restarts on the first item |
| `Ctrl+C` | Quits from any mode, including the help overlay, the Add Feed modal and the filter input |

---

## Data persistence

- All items are stored in a local SQLite database (`~/Library/Application Support/ma-veille/ma-veille.db`).
- The TUI only ever writes `read` status back to the DB — everything else is written by the daemon.
- Hidden sources, show-read toggle, relative dates, and active theme are session-only (not persisted).
- There is no sync, no cloud, no account.

---

## Out of scope

- Push notifications
- Filtering by keyword at ingest time
- Full-text search across item content
- Importing/exporting OPML
- Multiple instances (two daemons writing to the same DB produce no data corruption due to `INSERT OR IGNORE`, but the second daemon's metadata refresh may race with the first)
