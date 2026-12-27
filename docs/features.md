# Functional Specification

## Purpose

`ma-veille` is a personal tech-watch aggregator for the terminal. A background program, the *daemon*, collects updates from RSS/Atom feeds and Homebrew and stores them locally; you browse them in a keyboard-driven TUI.

---

## Sources

### RSS / Atom feeds
Any RSS 2.0 or Atom feed URL. Each feed has a name and can be enabled or disabled individually without removing it from the config. A feed larger than 20 MB is not read, and the daemon's log names it. An item already collected keeps the title and the text it had, even if the site corrects them later.

Useful feed types beyond blogs:
- GitHub releases: `https://github.com/<user>/<repo>/releases.atom`
- YouTube channels: `https://www.youtube.com/feeds/videos.xml?channel_id=<ID>`
- lobste.rs by tag: `https://lobste.rs/t/rust.rss`

### Homebrew (built-in)
Detects new formulae and casks when `brew update` runs. A package is new when ma-veille has never seen it, so packages added while the daemon was stopped are reported at its next start. The first time it reads Homebrew's catalogue, it only takes note of it. It also reports nothing when more than 1,000 packages of one kind would be new at once (Homebrew changed its cache, or the daemon was stopped for months), and the daemon log says so. Items include description, version, license, homepage and dependencies sourced from the local Homebrew cache — no network request needed. The detail panel shows this metadata when you select a Homebrew item. Metadata is also refreshed for existing items when the daemon starts and on every `brew update`, so descriptions and versions stay current.

Both cache formats are supported: Homebrew 7's `internal/packages.<bottle_tag>.jws.json`, and — for now — the `formula.jws.json` / `cask.jws.json` pair written by Homebrew 6. If neither can be read, new items still appear without a description, and the daemon logs a `[brew]` warning.

---

## Interface

Three-panel layout:

```
┌─ Sources ──────┬─ Items ───────────────────────────────┬─ Detail ──────────────────┐
│ ► All (5/12)   │ ● This Week in Rust     2h ago        │ Title: ...                │
│                │   Announcing Rust 1.82  yesterday     │ Source: ...               │
│ ─ Feeds ─────  │                                       │ Published: ...            │
│   This Week... │ ● Homebrew              3h ago        │ Fetched: ...              │
│ · The Register │   New formula: uv                     │ URL: ...                  │
│                │                                       │                           │
│ ─ Built-in ──  │                                       │ Description text...       │
│ ⌘ Homebrew     │                                       │                           │
└────────────────┴───────────────────────────────────────┴───────────────────────────┘
```

Focus cycles between panels with `Tab`. The active panel has a colored border.

A status bar on the bottom row lists the main keys. When the terminal is too narrow for all of them, whole hints are dropped, least important first (`[d] Dates`, `[T] Theme`, `[h] Hide`, `[u] Unread`, `[r] Read`, `[f] Manage feeds`, …); `[?] Help` and `[q] Quit` are always shown, and the help overlay lists every key.

### Sources panel

Lists all sources grouped into two sections:
- **─ Feeds** — RSS/Atom sources
- **─ Built-in** — Homebrew and any future non-RSS sources, prefixed with `⌘`

Section headers are display-only; navigation (`j`/`k`) skips over them automatically.

**Feeds follow `config.toml`.** The Feeds section lists only the feeds that have a `[[feeds]]` entry, enabled or not (a disabled feed is paused, not removed). When a feed is removed from `config.toml` by hand, it leaves the sidebar, `All`, the counts and the item list within 5 seconds; its items stay in the database and come back if the feed is added again, without being highlighted as new. Renaming a feed starts a new source: the items fetched under the old name are hidden with it, and the new name only shows posts published after the rename. Built-in sources have no `[[feeds]]` entry and are always listed. While `config.toml` is being saved, or does not parse, the last valid list is kept.

Each entry shows `name (unread/total)`, counted over every item in the database: hiding read items with `u` does not change the counts. A name too long for the panel ends with `…`: its counts stay whole.

**Visual states** (priority order, highest first):
1. **Highlight** — source recently received new items: bold, unread-dot color
2. **Active filter** — currently filtered source: bold, `►` prefix, border color
3. **Hidden** — source excluded from items list: dimmed, `·` prefix
4. **Default** — normal display

The `All` entry follows the same active/default logic: it shows the active style when no source filter is set.

### Items panel

Shows items from the active source filter (or all visible sources if none). Unread items are displayed in bold with a colored dot. Read items are dimmed. Homebrew items use the brew accent color for the source name column. When the terminal is narrow, the source names give way to the titles, down to no column at all: the Detail panel names the source of the selected item.

Dates can be shown as relative ("just now", "45m ago", "3h ago", "yesterday", "5d ago") or absolute (`YYYY-MM-DD`). Dates older than 7 days always show as absolute. They are those of the fetch: an article published long ago but just fetched comes first.

### Detail panel

Shows full metadata for the selected item: title, source type (RSS / Homebrew), when it was published (if the feed says so) and fetched, URL, and summary. The panel is scrollable with `j`/`k` when it has focus.

For Homebrew items, the summary contains: description, version, license (formulas only), homepage, and dependencies (formulas only).

For RSS items, the summary is the item's `<description>` field converted from HTML to plain text: paragraphs, line breaks and list items keep their own lines, entities such as `&amp;` show as their character, and links show their text only (the item's own URL is in the panel header). YouTube videos show their own description. Some feeds (e.g. the official HN RSS) provide very little content in that field.

RSS titles are converted the same way, on one line, and the text filter searches them as they are shown. A post without a title, as on Mastodon, shows the start of its text instead.

Summaries never carry control characters: feed text cannot send escape sequences to the terminal.

---

## Features

### Reading & tracking

- Items arrive as unread. Press `r` to toggle read/unread on the selected item. The change is written to the DB immediately and persists across restarts. If the database refuses the write, the item keeps its previous state and the status bar says the change was not saved.
- Press `o` (or `Enter` in the Items panel) to open the selected item's link in the default browser (on macOS, Linux and Windows). Only `http` and `https` links are opened: item links come from the feeds themselves, so any other kind (a local file, a network share, a link to another application) is refused. When a link is not opened, refused or because the system could not open it, the status bar says why until the next key press.
- Press `u` to toggle between showing all items and unread-only; the title of the list then says `(unread)`. This is **session-only** — the default on next launch is controlled by `show_read` in `config.toml`.

### Source filtering

Press `Enter` on a source in the Sources panel to filter the item list to that source. The active source is marked with `►`. Press `Enter` on `All` to clear the filter.

Sidebar counts stay accurate for every source at all times, even while a filter is active.

### Hiding sources

Press `h` on a source to hide it. Hidden sources are excluded from the items list but remain visible in the sidebar (dimmed, `·` prefix).

**Interaction with the active filter:** if you hide the source that is currently the active filter, the filter is automatically reset to `All` — otherwise the items panel would be empty with no way to notice why.

**Highlight still applies to hidden sources**: a hidden source can still receive the highlight notification if new items arrive for it. The highlight overrides the dimmed style, so you always see when something new is available even for hidden sources.

**Selecting a hidden source** via `Enter` automatically unhides it before applying the filter. The intent of selecting a source is to view its items, so hiding would conflict.

Hidden state is **session-only** — not persisted across restarts.

### Managing the feeds

Press `f` to open the Feeds window. It lists every feed of `config.toml` by name, with its unread and total items and its address (without its parameters, shown as `?…`, since they can hold a private token) — including a feed that has no items yet, which the sidebar does not show.

- `x` removes the selected feed, after a confirmation. Its items are hidden and stay in the database: they come back if the feed is added again with the same name. Checking the box with `Space` deletes them for good instead. The box is not there when the feed has no items, or shares its name with another feed: their items cannot be told apart.
- `p` pauses the selected feed, or resumes it. A paused feed is no longer fetched, and its items stay listed. Once resumed, it is fetched immediately.
- `+` adds a feed (see below), and `Enter` closes the window to show the items of the selected one, clearing the text filter; when they are all read, the status bar says how to see them.

Changes are written to `config.toml` at once; its comments and layout are kept. Removing a feed also removes the comment right above it, but not one that a blank line sets apart. When the feeds are written as a list (`feeds = [ … ]`), every comment between the feed and the one before goes with it.

### Adding a feed

Press `+` to open the Add Feed modal, from the main screen or the Feeds window.

The modal has two fields:
- **URL** — the RSS/Atom feed URL (required)
- **Name** — display name shown in the sidebar; suggested from the URL domain, which is also the name used when the field is left empty

What is not a valid `https://` or `http://` address is refused, and so is a name already taken by another feed or by Homebrew: items are stored under their source's name, so the two would be mixed up.

`Tab` switches between fields. `Enter` on the URL field moves to the Name field; `Enter` on the Name field confirms. `Esc` cancels at any time.

On confirmation:
1. The feed is added to `config.toml` — **persisted immediately**. The rest of the file, comments included, stays as it is. When the file has a mistake, nothing is saved and the modal says which one.
2. The modal closes, the Sources panel gets the focus, and the status bar confirms it for 2 seconds.
3. The daemon notices the change and fetches the new feed immediately (without waiting for the next scheduled interval).

Items appear within 5 seconds of being fetched.

### Highlight on new items

When the daemon writes new items to the database, the TUI notices which sources received them within 5 seconds and highlights them in the sidebar for 1.5 seconds. Showing or hiding read items with `u` highlights nothing: no item is new.

The first DB load at startup is excluded from highlight detection — items already in the database before the TUI launched are not treated as new.

### Text filter

Press `/` to open a text filter input (shown in the Items panel title). Only items whose title contains the typed string (case-insensitive) are shown. The filter combines with the active source filter. `Enter` closes the input and keeps the filter applied — it stays shown in the Items title (`Items / <text>`) so a shortened list is never unexplained. `Esc` clears the filter, whether the input is open or the filter was already confirmed.

### Themes

Four themes available: `dark`, `light`, `90s`, `neon`. Each has its own text colors and background. A theme that stays readable on the terminal's background uses that one instead, with its transparency or image: `dark` and `90s` on a dark terminal, `light` on a light one. `b` switches the current theme to the terminal's background or back to its own, and `terminal_background` in `config.toml` turns this off. Press `T` to cycle through them at runtime without restarting. When you quit, the theme you changed to, and the background chosen with `b` for each theme, are saved in `config.toml`, whose comments and layout stay as they are. Only you can then read the file: the address of a feed can hold a private token. See [themes.md](themes.md).

### Help overlay

Press `?` to open an overlay listing all keybindings grouped by category. Its title shows the running version (`Help — ma-veille <version>`). All other keys are inactive while the overlay is open, except `Ctrl+C`, which quits from any mode. Press `?` or `Esc` to close it.

From the shell, `ma-veille --version` (or `-V`) prints the same version and exits without opening the interface; `ma-veille-daemon --version` does the same for the daemon. Neither needs a config file or a database. `--help` (or `-h`) lists these options, and an unknown one is refused.

On a terminal too short for it (80×24 is the smallest supported size) it scrolls: `j`/`k` or `↓`/`↑` move through it, and its bottom border shows `↓ more`, `↑↓ more` or `↑ more` to tell which way there is more.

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
| Remove the filtered feed, in the Feeds window or from `config.toml` | Filter reset to All |
| Show a hidden feed from the Feeds window (`Enter`) | Source unhidden, then filtered |
| `Ctrl+C` | Quits from any mode, including the help overlay, the Feeds window, the Add Feed modal and the filter input |

---

## Data persistence

- All items are stored in a local SQLite database (`~/Library/Application Support/ma-veille/ma-veille.db` on macOS, `~/.local/share/ma-veille/ma-veille.db` on Linux, `%LOCALAPPDATA%\ma-veille\data\ma-veille.db` on Windows).
- The TUI only writes `read` status back to the DB, and deletes the items of a removed feed when asked — everything else is written by the daemon.
- The theme and its background are saved in `config.toml` when you quit.
- Hidden sources, show-read toggle and relative dates are session-only (not persisted).
- There is no sync, no cloud, no account.

---

## Out of scope

- Push notifications
- Filtering by keyword at ingest time
- Full-text search across item content
- Importing/exporting OPML
- Multiple instances (two daemons writing to the same DB store nothing twice, but the second daemon's metadata refresh may race with the first)
