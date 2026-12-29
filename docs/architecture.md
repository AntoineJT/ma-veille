# Architecture

How ma-veille is put together, and why. This page names the files each part lives in, but
no type or function, so that it stays true while the code moves; code-level pointers for
contributors and agents are in [CLAUDE.md](../CLAUDE.md).

## Overview

A workspace of three crates: what both programs use (`crates/core/`), the daemon
(`crates/daemon/`) and the terminal UI (`crates/tui/`). Neither program depends on the
other, and each lists only the third-party crates its job needs, so the compiler holds
the boundaries: the TUI cannot go on the network, the daemon cannot draw.

The two programs:

- **`ma-veille-daemon`** (`crates/daemon/src/main.rs`) — the background service. It watches
  Homebrew, polls RSS feeds, and writes what it finds to a local database. `brew services`
  starts it at login.
- **`ma-veille`** (`crates/tui/src/main.rs`) — the terminal UI. It reads the database, where it
  looks for changes every 5 seconds, and writes back two things only: whether an item is
  read, and the deletion of a removed feed's items when the user asks for it. The feeds
  added, removed or paused there go in `config.toml`, and so do the theme and its background
  when it quits.

The two never talk to each other: they only share the database and `config.toml`, where the
daemon finds the feeds changed from the UI. Either can be stopped, restarted or upgraded
without the other noticing, and the UI shows whatever the daemon stored while it was closed.

```mermaid
flowchart LR
    you(["You"])
    feeds["RSS / Atom feeds"]
    brew[("Homebrew's local cache")]
    config["config.toml"]

    subgraph mv["ma-veille"]
        daemon["ma-veille-daemon<br/>background service"]
        db[("Local database")]
        tui["ma-veille<br/>terminal UI"]
    end

    feeds -->|"fetched at the poll interval"| daemon
    brew -->|"watched, rewritten by brew update"| daemon
    config -->|"reread when saved"| daemon
    config -->|"feed list, at each reload"| tui
    daemon -->|"new items, descriptions"| db
    db -->|"reread when it changes"| tui
    tui -->|"read / unread, deletions"| db
    tui -->|"feeds added, removed, paused"| config
    you -->|"keys"| tui
    you -.->|"brew update, edits"| brew
    you -.-> config
```

## Daemon

The daemon runs three jobs side by side:

- **RSS poller** (`crates/daemon/src/rss.rs`) — fetches every enabled feed, then waits for the
  poll interval. A change of the feeds in `config.toml` cuts the wait short, so a feed just
  added is fetched at once, along with the others.
- **Homebrew watcher** (`crates/daemon/src/brew.rs`) — watches Homebrew's lists of package names
  in its local cache, which `brew update` rewrites. When they change, it works out which
  packages are new, describes them from the metadata Homebrew already downloaded
  (description, version, license, homepage, dependencies), stores them, and refreshes the
  description of every Homebrew item already stored. It reads nothing from the network.
  Both Homebrew 7's cache format and, for now, Homebrew 6's are read.
- **Config watcher** (`crates/daemon/src/config_watch.rs`, `crates/core/src/config.rs`) — rereads `config.toml`
  when it is saved and hands the new feed list to the RSS poller.

From `brew update` to the screen:

```mermaid
sequenceDiagram
    actor You
    participant Homebrew
    participant Daemon as ma-veille-daemon
    participant DB as Local database
    participant UI as ma-veille

    You->>Homebrew: brew update
    Homebrew->>Homebrew: rewrites its lists of package names
    Homebrew-->>Daemon: file change notification
    Daemon->>Daemon: waits for the lists to stop changing
    Daemon->>DB: compares the lists with the names already seen
    Daemon->>Homebrew: reads the cached metadata (no network)
    Daemon->>DB: stores the new packages and their names
    Daemon->>DB: refreshes the descriptions already stored
    loop every 5 seconds
        UI->>DB: anything written since the last time?
    end
    UI->>DB: loads the items and the counts
    UI->>You: the new packages, and Homebrew flashing in the sidebar
```

A package is new when ma-veille has never seen its name. It keeps its own record of the
names, for formulae and casks apart: the previous list Homebrew leaves beside the current
one is replaced at each `brew update`, so it misses what earlier ones added while the
daemon was stopped. Some lists only complete the record, rather than flooding the screen:

```mermaid
flowchart TD
    list["Homebrew's list changed,<br/>or the daemon starts"] --> readable{"Missing, empty or<br/>still being written?"}
    readable -->|yes| wait["Wait for its next change"]
    readable -->|no| first{"First list read?"}
    first -->|yes| record["Record the names,<br/>report nothing"]
    first -->|no| many{"More than 1,000<br/>unknown names?"}
    many -->|"yes: the list changed shape"| record
    many -->|no| report["Report the unknown names,<br/>then record them"]
```

The jobs fail independently. Without a Homebrew cache the watcher stops, says so in the
log, and RSS goes on. The RSS poller only stops on a fatal error; the daemon then exits
with an error, so that `brew services` restarts it.

## Terminal UI

The UI (`crates/tui/src/main.rs`, its events in `crates/tui/src/events.rs`, what each key
does in `crates/tui/src/input.rs`) waits for one of two things: a key, or the end of the
5 seconds after which it looks for changes in the database and in `config.toml`. It draws the
screen after each, and more often only while a highlight or a confirmation is about to go
away.

Its state rules — what a reload changes, what the sidebar lists, which item stays
selected, how filters combine — live in the TUI's library (`crates/tui/src/app.rs`), apart from
drawing (`crates/tui/src/ui.rs`), from the themes' colors (`crates/tui/src/theme.rs`) and from the
terminal, so they can be tested on their own and could serve another front end.

### Terminal's background

Unless `terminal_background` says otherwise, the terminal is asked for its background color at
startup (`crates/tui/src/main.rs`). It answers through the keyboard's input, where the
answer would pass for key presses, so it is asked before anything reads the keyboard, and
never again. A second question that nearly every terminal answers follows the first: its
answer alone means the terminal does not give its color. The wait lasts a second at most: on
a connection slower than that, the answer passes for key presses.

### Filtering

Each reload brings the items of every source, whatever the filter; filtering by source, by
text and hiding sources happens in memory. That keeps each source's count in the sidebar right
while the list shows only one of them. Source filters and hidden sources last for the
session only.

Feeds removed from `config.toml` disappear from the UI at the next reload, but their items
stay in the database: a typo in the config must not erase history, and adding the feed
back brings them back. Only the box in the UI's removal confirmation deletes them. While
`config.toml` is missing or does not parse — an editor halfway through saving it — the UI
keeps the last feed list it read.

### New-item highlight

When a reload brings items the UI had not loaded before, their sources flash in the
sidebar for a moment. "New" is decided from the order items were stored in, never from
counts, which reading an item or showing read items also changes. Items already there at
startup are not new.

## Data

One local database (`crates/core/src/db.rs`) holds the items (`crates/core/src/models.rs`), each
with a unique key (a feed item's id, or the Homebrew package name and kind) so that
nothing is stored twice, and the names of the Homebrew packages already seen. An item whose
feed gives it no id is recognized by its link and its publication date, so that a corrected
title does not make a second item.
Configuration lives in `config.toml`. Each sits in the platform's
usual directory for it, the same one on macOS; the Homebrew cache is only ever read.
