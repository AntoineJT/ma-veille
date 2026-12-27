# Keybindings

## Navigation

| Key | Action |
|-----|--------|
| `j` / `↓` | Move selection down |
| `k` / `↑` | Move selection up |
| `Tab` | Cycle focus: Sources → Items → Detail |
| `g` | Jump to the top of the panel |
| `G` | Jump to the bottom of the panel |

## Items

| Key | Action |
|-----|--------|
| `o` | Open selected item URL in the default browser |
| `Enter` | Open URL (Items panel) / apply source filter (Sources panel) |
| `r` | Toggle read / unread on selected item |
| `u` | Toggle between showing all items and unread-only |

## Sources panel

| Key | Action |
|-----|--------|
| `Enter` | Filter the item list to the selected source |
| `h` | Hide / show the selected source (session-only) |

Selecting a hidden source via `Enter` automatically unhides it.

## Feeds window

| Key | Action |
|-----|--------|
| `f` | Open / close the window, from any panel |
| `j` / `k` / `↓` / `↑` | Move selection |
| `+` | Add a feed |
| `x` | Remove the selected feed, after a confirmation |
| `Space` | In that confirmation: also delete the feed's items |
| `p` | Pause the selected feed, or resume it |
| `Enter` | Close the window and show the feed's items / confirm the removal |
| `Esc` | Close the window / cancel the removal |

## Add Feed modal

| Key | Action |
|-----|--------|
| `Tab` | Switch between URL and Name fields (auto-suggests name from URL) |
| `Enter` | Advance to Name field / confirm |
| `Esc` | Cancel |

## Display

| Key | Action |
|-----|--------|
| `d` | Toggle between relative dates ("2h ago") and absolute dates |
| `T` | Cycle through themes: dark → light → 90s → neon → dark |
| `b` | Draw the current theme on your terminal's background, or on its own again |
| `/` | Open text filter input |
| `Esc` | Clear text filter / close help overlay |

## General

| Key | Action |
|-----|--------|
| `+` | Open the Add Feed modal, from any panel or the Feeds window |
| `?` | Open / close the help overlay |
| `q` | Quit |
| `Ctrl+C` | Quit, from any mode (help overlay, Feeds window, Add Feed modal, filter input included) |

## Detail panel scrolling

When focus is on the Detail panel, `j` / `k` scroll the content up and down.

## Help overlay scrolling

On a terminal shorter than the help overlay (37 rows), `j` / `k` or `↓` / `↑` scroll it.
