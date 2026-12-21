# Themes

Set the default theme in `config.toml`:

```toml
[app]
theme = "dark"   # dark | light | 90s | neon
```

Press `T` in the TUI to cycle through all themes at runtime without restarting. An unknown name falls back to `dark`, and the status bar says so.

Each theme paints its own background and text color over the whole screen, popups included, so it looks the same whatever your terminal's own colors. `dark` and `90s` are on a dark background, `light` and `neon` on a light one. Colors are 24-bit RGB on terminals that announce true color in `COLORTERM` (`truecolor` or `24bit`: iTerm2, WezTerm, Alacritty, kitty, Ghostty and others). Elsewhere each color is replaced by the nearest of the 256 xterm colors, which every modern terminal shows, Terminal.app included.

Except in `neon`, text is kept at a contrast of at least 4.5:1 against its background, the WCAG AA level, and unread dots and the focused border at 3:1 or more.

## Available themes

### `dark` (default)
![dark theme](assets/screenshots/ma-veille-dark.svg)

Near-black background, light gray text. Cyan for unread dots and the focused panel, blue links, green for Homebrew.

### `light`
![light theme](assets/screenshots/ma-veille-light.svg)

Off-white background, near-black text. Blue for unread dots, the focused panel and the status bar; pale blue for the selected row.

### `90s`
![90s theme](assets/screenshots/ma-veille-90s.svg)

The 16-color CGA palette on black: magenta dots and borders, cyan source names, green dates, red section headers, a yellow selected row and a magenta status bar.

### `neon`
![neon theme](assets/screenshots/ma-veille-neon.svg)

White background. Rose `#FF6090` for the focused border, section headers, the selected row and the status bar; amber `#FFC200` unread dots, electric-blue `#00B4FF` source names and links, neon-purple `#A000FF` dates. Its bright accents are kept as designed, so some of them fall below the contrast levels the other themes keep.

## Cycle order

`dark` → `light` → `90s` → `neon` → `dark`
