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

/// The two kinds of terminal background a theme can be drawn on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shade {
    Dark,
    Light,
}

impl Shade {
    /// The shade of a background, or `None` for one in between, on which no theme is
    /// readable. The limits are where the themes of each shade would fall below a
    /// contrast of 3:1 (tested).
    pub fn of(background: Color) -> Option<Self> {
        match luminance(background)? {
            l if l <= 0.038 => Some(Shade::Dark),
            l if l >= 0.55 => Some(Shade::Light),
            _ => None,
        }
    }

    /// The themes that stay readable on a terminal background of this shade. Not neon,
    /// whose accents are already pale on its own white.
    pub fn themes(self) -> Vec<ThemeMode> {
        match self {
            Shade::Dark => vec![ThemeMode::Dark, ThemeMode::Nineties],
            Shade::Light => vec![ThemeMode::Light],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    /// Background of the whole screen, and the text color on it: each theme paints
    /// its own rather than inheriting the terminal's, unless the user asks for the
    /// terminal's (`Color::Reset`).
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

/// WCAG relative luminance, from 0 (black) to 1 (white); `None` for a color the
/// terminal's own palette decides.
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
#[path = "theme_tests.rs"]
mod tests;
