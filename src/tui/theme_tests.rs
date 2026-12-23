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

/// WCAG relative luminance; `None` for a color the terminal's own palette decides.
fn luminance(c: Color) -> Option<f64> {
    let Color::Rgb(r, g, b) = c else { return None };
    let lin = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b))
}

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
