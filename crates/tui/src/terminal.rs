// SPDX-License-Identifier: GPL-3.0-or-later

//! Asks the terminal for the color of its background.
//!
//! The answer comes back through the keyboard, where it would be taken for key presses:
//! ask before anything reads the keyboard.

use ratatui::style::Color;
use terminal_colorsaurus::{QueryOptions, background_color};

/// The terminal's background color, or `None` when it does not say. Waits for the answer,
/// a few milliseconds locally and a second at most.
pub fn background() -> Option<Color> {
    let (r, g, b) = background_color(QueryOptions::default())
        .ok()?
        .scale_to_8bit();
    Some(Color::Rgb(r, g, b))
}
