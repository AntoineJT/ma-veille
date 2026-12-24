// SPDX-License-Identifier: GPL-3.0-or-later

//! Asks the terminal for the color of its background.
//!
//! The answer comes back through the keyboard, where it would be taken for key presses:
//! ask before anything reads the keyboard, and drop an answer that comes too late.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Color;

/// The terminal's background color, or `None` when it does not say. Waits for the answer,
/// a few milliseconds locally and a second at most. Needs raw mode, or the answer waits
/// for Enter.
#[cfg(unix)]
pub fn background() -> Option<Color> {
    parse_background(&ask().ok()?)
}

#[cfg(not(unix))]
pub fn background() -> Option<Color> {
    None
}

#[cfg(unix)]
fn ask() -> std::io::Result<Vec<u8>> {
    use rustix::termios::{OptionalActions, SpecialCodeIndex, tcgetattr, tcsetattr};

    let tty = std::fs::File::options()
        .read(true)
        .write(true)
        .open("/dev/tty")?;
    let before = tcgetattr(&tty)?;
    // A read returns after a tenth of a second without input, instead of waiting for a
    // key press when the terminal does not answer.
    let mut timed = before.clone();
    timed.special_codes[SpecialCodeIndex::VMIN] = 0;
    timed.special_codes[SpecialCodeIndex::VTIME] = 1;
    tcsetattr(&tty, OptionalActions::Now, &timed)?;
    let reply = exchange(&tty);
    tcsetattr(&tty, OptionalActions::Now, &before)?;
    reply
}

/// Sends the question (OSC 11), then one that nearly every terminal answers (DA1), in
/// order: once DA1's answer is there, no other is coming.
#[cfg(unix)]
fn exchange(mut tty: &std::fs::File) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    tty.write_all(b"\x1b]11;?\x1b\\\x1b[c")?;
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut reply = Vec::new();
    let mut chunk = [0; 256];
    while !has_device_attributes(&reply) && Instant::now() < deadline {
        let n = tty.read(&mut chunk)?;
        reply.extend_from_slice(&chunk[..n]);
    }
    Ok(reply)
}

/// Whether `reply` holds a whole answer to DA1: `ESC [ ? digits and semicolons c`.
#[cfg(any(unix, test))]
fn has_device_attributes(reply: &[u8]) -> bool {
    reply.windows(3).enumerate().any(|(i, w)| {
        w == b"\x1b[?"
            && reply[i + 3..]
                .iter()
                .find(|b| !b.is_ascii_digit() && **b != b';')
                == Some(&b'c')
    })
}

/// The color in an answer to OSC 11: `ESC ] 11 ; rgb:RRRR/GGGG/BBBB`, or `rgba:` with an
/// opacity after it, each component on one to four hexadecimal digits.
#[cfg(any(unix, test))]
fn parse_background(reply: &[u8]) -> Option<Color> {
    let text = String::from_utf8_lossy(reply);
    let (_, value) = text.split_once("\x1b]11;")?;
    let value = value
        .strip_prefix("rgb:")
        .or_else(|| value.strip_prefix("rgba:"))?;
    let end = value.find(['\x1b', '\x07'])?;
    let mut parts = value[..end].split('/').map(component);
    Some(Color::Rgb(parts.next()??, parts.next()??, parts.next()??))
}

/// A component scaled to 0–255: `f`, `ff` and `ffff` are all the maximum.
#[cfg(any(unix, test))]
fn component(hex: &str) -> Option<u8> {
    if !(1..=4).contains(&hex.len()) {
        return None;
    }
    let max = (1u32 << (4 * hex.len())) - 1;
    let value = u32::from_str_radix(hex, 16).ok()?;
    u8::try_from((value * 255 + max / 2) / max).ok()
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
