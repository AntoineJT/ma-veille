# Themes

Set the theme in `config.toml`:

```toml
[app]
theme = "dark"   # dark | light | 90s | neon
```

Press `T` in the TUI to cycle through all themes at runtime without restarting. The last one is saved in `config.toml` when you quit. An unknown name falls back to `dark`, and the status bar says so.

Each theme has its own text colors and background, over the whole screen, popups included. When it stays readable on [your terminal's background](#your-terminals-background), it uses that one instead of its own. `dark` and `90s` are on a dark background, `light` and `neon` on a light one. Colors are 24-bit RGB on terminals that announce true color in `COLORTERM` (`truecolor` or `24bit`: iTerm2, WezTerm, Alacritty, kitty, Ghostty and others). Elsewhere each color is replaced by the nearest of the 256 xterm colors, which every modern terminal shows, Terminal.app included.

Except in `neon`, text is kept at a contrast of at least 4.5:1 against its background, the WCAG AA level, and unread dots and the focused border at 3:1 or more.

## Your terminal's background

The themes that stay readable on your terminal's background are drawn on it, with its transparency or image. `terminal_background` in `config.toml` changes that:

```toml
[app]
terminal_background = "off"
```

| Value | Themes on your terminal's background |
|---|---|
| `"auto"` (default) | those below, depending on the color your terminal gives at startup |
| `"dark"` | `dark`, `90s` |
| `"light"` | `light` |
| `"off"` | none |

The other themes keep their own background. On your terminal's, the main text stays at a contrast of 4.5:1 or more on common backgrounds, and the rest at 3:1. Press `b` in the TUI to switch the current theme, whichever it is, to your terminal's background or back to its own. When you quit, that choice is saved for this theme in `config.toml`, and wins over `terminal_background`:

```toml
[app.backgrounds]
neon = "terminal"   # or "own"
```

Use `"dark"` or `"light"` when `"auto"` gets it wrong or cannot tell:

- Some terminals do not give their color (GNU Screen, PuTTY): every theme then keeps its own background, as it does when your terminal's is neither dark nor light enough.
- With an image or a transparent background, the terminal gives the plain color it is configured with, not what you see.

The color is read at startup only. If your terminal turns from dark to light, or back, while `ma-veille` is open, press `b` to give the theme its own background again, or restart `ma-veille`.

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
