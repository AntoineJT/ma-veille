// SPDX-License-Identifier: GPL-3.0-or-later

//! The themes: their names, and the colors each one draws with.

use ratatui::style::Color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThemeMode {
    Dark,
    Light,
    Nineties,
    Neon,
}

impl ThemeMode {
    /// Every theme, in the order `T` cycles through them.
    pub const ALL: [ThemeMode; 4] = [
        ThemeMode::Dark,
        ThemeMode::Light,
        ThemeMode::Nineties,
        ThemeMode::Neon,
    ];

    pub fn toggle(self) -> Self {
        let next = Self::ALL
            .iter()
            .position(|&t| t == self)
            .map_or(0, |i| i + 1);
        Self::ALL[next % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
            ThemeMode::Nineties => "90s",
            ThemeMode::Neon => "neon",
        }
    }

    /// The theme a `config.toml` name stands for; `None` for an unknown name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    /// Background of the whole screen, and the text color on it: each theme paints
    /// its own rather than inheriting the terminal's.
    pub bg: Color,
    pub fg: Color,
    /// Borders of the panels that do not have focus.
    pub border_fg: Color,
    pub unread_dot: Color,
    pub read_fg: Color,
    pub source_fg: Color,
    pub date_fg: Color,
    pub focused_border: Color,
    pub url_fg: Color,
    pub highlight_bg: Color,
    pub highlight_fg: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub section_fg: Color,
    pub brew_fg: Color,
}

impl Palette {
    // Every color is RGB: named ANSI colors are remapped by each terminal's own
    // palette, and the background is the theme's, not the terminal's. Text is at
    // least 4.5:1 against what it is drawn on, indicators 3:1 (tested below), except
    // in neon, whose accents are kept as designed.

    pub fn dark() -> Self {
        Self {
            bg: Color::Rgb(28, 28, 30),
            fg: Color::Rgb(220, 220, 222),
            border_fg: Color::Rgb(88, 88, 95),
            unread_dot: Color::Rgb(0, 200, 220),
            read_fg: Color::Rgb(138, 138, 142),
            source_fg: Color::Rgb(190, 190, 195),
            date_fg: Color::Rgb(138, 138, 142),
            focused_border: Color::Rgb(0, 200, 220),
            url_fg: Color::Rgb(110, 170, 255),
            highlight_bg: Color::Rgb(60, 62, 72),
            highlight_fg: Color::Rgb(245, 245, 245),
            status_bg: Color::Rgb(50, 52, 60),
            status_fg: Color::Rgb(235, 235, 235),
            section_fg: Color::Rgb(138, 138, 142),
            brew_fg: Color::Rgb(90, 200, 120),
        }
    }

    pub fn light() -> Self {
        Self {
            bg: Color::Rgb(250, 250, 250),
            fg: Color::Rgb(30, 30, 30),
            border_fg: Color::Rgb(175, 175, 175),
            unread_dot: Color::Rgb(0, 95, 210),
            read_fg: Color::Rgb(105, 105, 105),
            source_fg: Color::Rgb(70, 70, 70),
            date_fg: Color::Rgb(105, 105, 105),
            focused_border: Color::Rgb(0, 95, 210),
            url_fg: Color::Rgb(0, 85, 190),
            highlight_bg: Color::Rgb(210, 228, 252),
            highlight_fg: Color::Rgb(20, 20, 20),
            status_bg: Color::Rgb(0, 95, 210),
            status_fg: Color::Rgb(255, 255, 255),
            section_fg: Color::Rgb(105, 105, 105),
            brew_fg: Color::Rgb(0, 125, 50),
        }
    }

    /// The 16-color CGA palette on black.
    pub fn nineties() -> Self {
        Self {
            bg: Color::Rgb(0, 0, 0),
            fg: Color::Rgb(170, 170, 170),
            border_fg: Color::Rgb(85, 85, 85),
            unread_dot: Color::Rgb(255, 85, 255),
            read_fg: Color::Rgb(128, 128, 128),
            source_fg: Color::Rgb(85, 255, 255),
            date_fg: Color::Rgb(85, 255, 85),
            focused_border: Color::Rgb(255, 85, 255),
            url_fg: Color::Rgb(85, 255, 255),
            highlight_bg: Color::Rgb(255, 255, 85),
            highlight_fg: Color::Rgb(0, 0, 0),
            status_bg: Color::Rgb(170, 0, 170),
            status_fg: Color::Rgb(255, 255, 85),
            section_fg: Color::Rgb(255, 85, 85),
            brew_fg: Color::Rgb(85, 255, 85),
        }
    }

    /// Rose #FF6090, amber #FFC200, electric blue and neon purple on white. Its
    /// accents are kept as designed rather than darkened for contrast: the one theme
    /// exempt from the contrast rule below, by choice.
    pub fn neon() -> Self {
        Self {
            bg: Color::Rgb(255, 255, 255),
            fg: Color::Rgb(29, 29, 29),
            border_fg: Color::Rgb(29, 29, 29),
            unread_dot: Color::Rgb(255, 194, 0),
            read_fg: Color::Rgb(129, 131, 131),
            source_fg: Color::Rgb(0, 180, 255),
            date_fg: Color::Rgb(160, 0, 255),
            focused_border: Color::Rgb(255, 96, 144),
            url_fg: Color::Rgb(0, 180, 255),
            highlight_bg: Color::Rgb(255, 96, 144),
            highlight_fg: Color::Rgb(255, 255, 255),
            status_bg: Color::Rgb(255, 96, 144),
            status_fg: Color::Rgb(255, 255, 255),
            section_fg: Color::Rgb(255, 96, 144),
            brew_fg: Color::Rgb(0, 220, 100),
        }
    }
}

impl Palette {
    /// The theme's palette for a terminal with or without 24-bit color.
    pub fn for_terminal(theme: ThemeMode, true_color: bool) -> Self {
        let p = Palette::from(theme);
        if true_color { p } else { p.map(nearest_256) }
    }

    /// Every color of the palette, `f` applied to each.
    fn map(self, mut f: impl FnMut(Color) -> Color) -> Self {
        Self {
            bg: f(self.bg),
            fg: f(self.fg),
            border_fg: f(self.border_fg),
            unread_dot: f(self.unread_dot),
            read_fg: f(self.read_fg),
            source_fg: f(self.source_fg),
            date_fg: f(self.date_fg),
            focused_border: f(self.focused_border),
            url_fg: f(self.url_fg),
            highlight_bg: f(self.highlight_bg),
            highlight_fg: f(self.highlight_fg),
            status_bg: f(self.status_bg),
            status_fg: f(self.status_fg),
            section_fg: f(self.section_fg),
            brew_fg: f(self.brew_fg),
        }
    }

    /// Every color of the palette, for the tests that check them all.
    #[cfg(test)]
    fn colors(self) -> Vec<Color> {
        let mut all = Vec::new();
        self.map(|c| {
            all.push(c);
            c
        });
        all
    }
}

/// The xterm 256-color entry closest to `c`, for terminals without 24-bit color.
/// Searches the 6×6×6 color cube (16–231) and the gray ramp (232–255), the entries
/// whose RGB values xterm defines; 0–15 are left out, as every terminal remaps them.
pub fn nearest_256(c: Color) -> Color {
    let Color::Rgb(r, g, b) = c else { return c };
    let dist = |(x, y, z): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        d(r, x) + d(g, y) + d(b, z)
    };
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |v: u8| {
        (0..6)
            .min_by_key(|&i| (LEVELS[i] as i32 - v as i32).abs())
            .unwrap_or_default()
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let cube_index = 16 + 36 * ri + 6 * gi + bi;
    let gray_step = ((r as u32 + g as u32 + b as u32) / 3).saturating_sub(8) / 10;
    let gray_step = gray_step.min(23) as u8;
    let v = 8 + 10 * gray_step;
    if dist((v, v, v)) < dist(cube) {
        Color::Indexed(232 + gray_step)
    } else {
        Color::Indexed(cube_index as u8)
    }
}

impl From<ThemeMode> for Palette {
    fn from(theme: ThemeMode) -> Self {
        match theme {
            ThemeMode::Dark => Palette::dark(),
            ThemeMode::Light => Palette::light(),
            ThemeMode::Nineties => Palette::nineties(),
            ThemeMode::Neon => Palette::neon(),
        }
    }
}

#[cfg(test)]
mod tests {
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
}
