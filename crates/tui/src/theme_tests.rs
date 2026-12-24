// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

// ── theme ─────────────────────────────────────────────────────────────────

#[test]
fn theme_toggle_cycles_all_modes() {
    assert_eq!(ThemeMode::Dark.toggle(), ThemeMode::Light);
    assert_eq!(ThemeMode::Light.toggle(), ThemeMode::Nineties);
    assert_eq!(ThemeMode::Nineties.toggle(), ThemeMode::Neon);
    assert_eq!(ThemeMode::Neon.toggle(), ThemeMode::Dark);
}

#[test]
fn theme_from_str() {
    assert_eq!(ThemeMode::from_name("dark"), Some(ThemeMode::Dark));
    assert_eq!(ThemeMode::from_name("light"), Some(ThemeMode::Light));
    assert_eq!(ThemeMode::from_name("90s"), Some(ThemeMode::Nineties));
    assert_eq!(ThemeMode::from_name("neon"), Some(ThemeMode::Neon));
    assert_eq!(ThemeMode::from_name("unknown"), None);
}

#[test]
fn theme_names() {
    assert_eq!(ThemeMode::Dark.name(), "dark");
    assert_eq!(ThemeMode::Light.name(), "light");
    assert_eq!(ThemeMode::Nineties.name(), "90s");
    assert_eq!(ThemeMode::Neon.name(), "neon");
}

// ── theme contrast ───────────────────────────────────────────────────────

fn contrast(a: Color, b: Color) -> f64 {
    let (a, b) = (luminance(a).unwrap(), luminance(b).unwrap());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

// Regression: themes left the background, and some text colors, to the terminal,
// so the same theme was readable on one terminal and not on another: white on
// yellow in 90s on a dark terminal, light gray on white in light.
#[test]
fn every_theme_sets_its_own_colors_with_readable_contrast() {
    for theme in ThemeMode::ALL {
        let p = Palette::from(theme);
        let all = p.colors();
        assert!(
            all.iter().all(|c| luminance(*c).is_some()),
            "{theme:?}: a color is left to the terminal's palette"
        );
        // neon keeps its original accents, below these ratios, by choice.
        if theme == ThemeMode::Neon {
            continue;
        }
        // Text: WCAG AA, 4.5:1.
        for (name, fg, bg) in [
            ("text", p.fg, p.bg),
            ("read", p.read_fg, p.bg),
            ("source", p.source_fg, p.bg),
            ("date", p.date_fg, p.bg),
            ("url", p.url_fg, p.bg),
            ("section", p.section_fg, p.bg),
            ("brew", p.brew_fg, p.bg),
            ("selection", p.highlight_fg, p.highlight_bg),
            ("status bar", p.status_fg, p.status_bg),
        ] {
            let c = contrast(fg, bg);
            assert!(c >= 4.5, "{theme:?}: {name} contrast {c:.2} < 4.5");
        }
        // Indicators and borders: 3:1.
        for (name, fg) in [
            ("unread dot", p.unread_dot),
            ("focused border", p.focused_border),
        ] {
            let c = contrast(fg, p.bg);
            assert!(c >= 3.0, "{theme:?}: {name} contrast {c:.2} < 3");
        }
    }
}

// Regression: every theme color became 24-bit RGB, which terminals without
// true color (Terminal.app before macOS 26, tmux without RGB, Linux consoles)
// misread. There, each color goes to the nearest of the 256 xterm colors.
#[test]
fn without_true_color_every_theme_uses_the_256_color_palette() {
    for theme in ThemeMode::ALL {
        let p = Palette::for_terminal(theme, false);
        let all = p.colors();
        assert!(
            all.iter().all(|c| matches!(c, Color::Indexed(_))),
            "{theme:?}: {all:?}"
        );
    }
    assert_eq!(nearest_256(Color::Rgb(0, 0, 0)), Color::Indexed(16));
    assert_eq!(nearest_256(Color::Rgb(255, 255, 255)), Color::Indexed(231));
    assert_eq!(nearest_256(Color::Rgb(28, 28, 28)), Color::Indexed(234));
    assert_eq!(nearest_256(Color::Rgb(255, 96, 144)), Color::Indexed(204));
    assert_eq!(
        Palette::for_terminal(ThemeMode::Neon, true).bg,
        Palette::neon().bg
    );
}

// ── terminal background ──────────────────────────────────────────────────

/// Popular terminal backgrounds.
const DARK_BACKGROUNDS: [(&str, Color); 5] = [
    ("black", Color::Rgb(0, 0, 0)),
    ("Catppuccin Mocha", Color::Rgb(0x1e, 0x1e, 0x2e)),
    ("Dracula", Color::Rgb(0x28, 0x2a, 0x36)),
    ("Solarized dark", Color::Rgb(0x00, 0x2b, 0x36)),
    ("Nord", Color::Rgb(0x2e, 0x34, 0x40)),
];
const LIGHT_BACKGROUNDS: [(&str, Color); 3] = [
    ("white", Color::Rgb(255, 255, 255)),
    ("Solarized light", Color::Rgb(0xfd, 0xf6, 0xe3)),
    ("Catppuccin Latte", Color::Rgb(0xef, 0xf1, 0xf5)),
];

/// 4.5:1 for the main text and 3:1 for the rest: less than on a theme's own background,
/// as many dark terminals are a little lighter than ours.
fn assert_readable(theme: ThemeMode, name: &str, bg: Color) {
    let p = Palette::from(theme);
    let c = contrast(p.fg, bg);
    assert!(c >= 4.5, "{theme:?} on {name}: text contrast {c:.2} < 4.5");
    for fg in [
        p.read_fg,
        p.source_fg,
        p.date_fg,
        p.url_fg,
        p.section_fg,
        p.brew_fg,
        p.unread_dot,
        p.focused_border,
    ] {
        let c = contrast(fg, bg);
        assert!(c >= 3.0, "{theme:?} on {name}: {fg:?} contrast {c:.2} < 3");
    }
}

#[test]
fn themes_stay_readable_on_the_terminal_backgrounds_they_suit() {
    for (shade, backgrounds) in [
        (Shade::Dark, &DARK_BACKGROUNDS[..]),
        (Shade::Light, &LIGHT_BACKGROUNDS[..]),
    ] {
        for theme in shade.themes() {
            for (name, bg) in backgrounds {
                assert_readable(theme, name, *bg);
            }
        }
    }
}

#[test]
fn a_terminal_background_is_dark_light_or_neither() {
    for (name, bg) in DARK_BACKGROUNDS {
        assert_eq!(Shade::of(bg), Some(Shade::Dark), "{name}");
    }
    for (name, bg) in LIGHT_BACKGROUNDS {
        assert_eq!(Shade::of(bg), Some(Shade::Light), "{name}");
    }
    assert_eq!(Shade::of(Color::Rgb(128, 128, 128)), None);
    // Every gray given a shade suits its themes: the limits are not too generous.
    for v in 0..=255 {
        let gray = Color::Rgb(v, v, v);
        for theme in Shade::of(gray).map(Shade::themes).unwrap_or_default() {
            assert_readable(theme, &format!("gray {v}"), gray);
        }
    }
}
