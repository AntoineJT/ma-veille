# Themes

Set the default theme in `config.toml`:

```toml
[app]
theme = "dark"   # dark | light | 90s | neon
```

Press `T` in the TUI to cycle through all themes at runtime without restarting.

## Available themes

### `dark` (default)
Standard dark-background theme. Cyan accents, gray for read items, dark gray highlights.

### `light`
Adapted for light-background terminals. Blue accents, `LightBlue` highlight for selected rows.

### `90s`
Vibrant ANSI palette: magenta dots, cyan source names, green dates, red section headers, yellow selection highlight, magenta status bar. Uses standard 8-color ANSI — works on all terminals.

### `neon`
True-color RGB palette designed for light backgrounds. Rose pink `#FF6090` for borders, selection and status bar. Amber `#FFC200` for unread dots. Electric blue `#00B4FF` for source names. Neon purple `#A000FF` for dates. Requires a true-color terminal (iTerm2, Alacritty, WezTerm, kitty, etc.).

## Cycle order

`dark` → `light` → `90s` → `neon` → `dark`
