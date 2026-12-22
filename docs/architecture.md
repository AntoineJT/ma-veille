# Architecture

How ma-veille is put together, and why. This page names the files each part lives in, but
no type or function, so that it stays true while the code moves; code-level pointers for
contributors and agents are in [CLAUDE.md](../CLAUDE.md).

## Overview

Two programs share one library (`src/lib.rs`), in three parts: what both use
(`src/shared/`), the daemon's sources (`src/daemon/`) and the terminal UI (`src/tui/`).
Neither of the last two imports the other, and `src/shared/` imports neither;
`tests/architecture.rs` checks it, along with where each third-party crate may be used.

The two programs:

- **`ma-veille-daemon`** (`src/bin/daemon.rs`) — the background service. It watches
  Homebrew, polls RSS feeds, and writes what it finds to a local database. `brew services`
  starts it at login.
- **`ma-veille`** (`src/bin/tui.rs`) — the terminal UI. It only reads the database, every
  5 seconds, and writes back one thing: whether an item is read.

The two never talk to each other: the database is their only link. Either can be stopped,
restarted or upgraded without the other noticing, and the UI shows whatever the daemon
stored while it was closed.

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
    db -->|"read every 5 s"| tui
    tui -->|"read / unread"| db
    you -->|"keys"| tui
    you -.->|"brew update, edits"| brew
    you -.-> config
```

## Daemon

The daemon runs three jobs side by side:

- **RSS poller** (`src/daemon/rss.rs`) — fetches every enabled feed, then waits for the
  poll interval. Saving `config.toml` cuts the wait short, so a feed just added is fetched
  at once, along with the others.
- **Homebrew watcher** (`src/daemon/brew.rs`) — watches Homebrew's lists of package names
  in its local cache, which `brew update` rewrites. When they change, it works out which
  packages are new, describes them from the metadata Homebrew already downloaded
  (description, version, license, homepage, dependencies), stores them, and refreshes the
  description of every Homebrew item already stored. It reads nothing from the network.
  When the lists are missing, or look nothing like the previous ones (more than 1,000 new
  names at once), it reports nothing rather than flooding the list. Both Homebrew 7's
  cache format and, for now, Homebrew 6's are read.
- **Config watcher** (`src/bin/daemon.rs`, `src/shared/config.rs`) — rereads `config.toml`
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
    Daemon->>Daemon: waits 200 ms for both lists to settle
    Daemon->>Daemon: compares the lists, keeps the new names
    Daemon->>Homebrew: reads the cached metadata (no network)
    Daemon->>DB: stores the new packages
    Daemon->>DB: refreshes the descriptions already stored
    loop every 5 seconds
        UI->>DB: loads every item and the counts
    end
    UI->>You: the new packages, and Homebrew flashing in the sidebar
```

The jobs fail independently. Without a Homebrew cache the watcher stops, says so in the
log, and RSS goes on. The RSS poller only stops on a fatal error; the daemon then exits
with an error, so that `brew services` restarts it.

## Terminal UI

The UI (`src/bin/tui.rs`, its events in `src/tui/events.rs`) reacts to three things: a key
press, a 5-second timer that reloads from the database, and a faster tick that keeps the
screen current (relative dates, highlights).

Its state rules — what a reload changes, what the sidebar lists, which item stays
selected, how filters combine — live in the shared library (`src/tui/app.rs`), apart from
drawing (`src/tui/ui.rs`), from the themes' colors (`src/tui/theme.rs`) and from the
terminal, so they can be tested on their own and could serve another front end.

### Filtering

Every item is loaded on each reload, whatever the filter; filtering by source, by text and
hiding sources happens in memory. That keeps each source's count in the sidebar right
while the list shows only one of them. Source filters and hidden sources last for the
session only.

Feeds removed from `config.toml` disappear from the UI at the next reload, but their items
stay in the database: a typo in the config must not erase history, and adding the feed
back brings them back. While `config.toml` is missing or does not parse — an editor
halfway through saving it — the UI keeps the last feed list it read.

### New-item highlight

When a reload brings items the UI had not loaded before, their sources flash in the
sidebar for a moment. "New" is decided from the order items were stored in, never from
counts, which reading an item or showing read items also changes. Items already there at
startup are not new.

## Data

One local database (`src/shared/db.rs`) holds the items (`src/shared/models.rs`), each
with a unique key (a feed item's id, or the Homebrew package name and kind) so that
nothing is stored twice. Configuration lives in `config.toml`. Both sit in the platform's
application data directory; the Homebrew cache is only ever read.
