// SPDX-License-Identifier: GPL-3.0-or-later

//! Asks the terminal for the color of its background.
//!
//! The answer comes back through the keyboard, where it would be taken for key presses:
//! ask before anything reads the keyboard, and drop an answer that comes too late.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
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

/// Recognizes an answer to OSC 11 that came after the wait, among the key presses it is
/// then read as: `ESC ]` as Alt+], each character as its key, and the end as Alt+\ or
/// Ctrl+G. (An answer to DA1 needs nothing: crossterm knows it and drops it.)
#[derive(Default)]
pub struct LateAnswer {
    /// What came of the answer so far, after its `ESC ]`; `None` outside of one.
    text: Option<String>,
}

impl LateAnswer {
    /// Whether `event` is part of an answer rather than a key press.
    pub fn takes(&mut self, event: &Event) -> bool {
        const START: &str = "11;";
        const LONGEST: usize = "11;rgba:ffff/ffff/ffff/ffff".len();

        let Event::Key(KeyEvent {
            code, modifiers, ..
        }) = *event
        else {
            return false; // a resize can come amid an answer
        };
        let KeyCode::Char(c) = code else {
            self.text = None;
            return false;
        };
        if c == ']' && modifiers == KeyModifiers::ALT {
            self.text = Some(String::new());
            return true;
        }
        let Some(mut text) = self.text.take() else {
            return false;
        };
        if text.starts_with(START)
            && matches!(
                (c, modifiers),
                ('\\', KeyModifiers::ALT) | ('g', KeyModifiers::CONTROL)
            )
        {
            return true;
        }
        text.push(c);
        let expected = if text.len() <= START.len() {
            START.starts_with(&text)
        } else {
            text.len() <= LONGEST && (c.is_ascii_hexdigit() || "rg:/".contains(c))
        };
        // An uppercase digit comes with Shift.
        let part = expected && (modifiers - KeyModifiers::SHIFT).is_empty();
        if part {
            self.text = Some(text);
        }
        part
    }
}

#[cfg(test)]
#[path = "terminal_tests.rs"]
mod tests;
