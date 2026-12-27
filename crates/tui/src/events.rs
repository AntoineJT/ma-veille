// SPDX-License-Identifier: GPL-3.0-or-later

use crossterm::event::{self, Event};
use std::io;
use std::time::Duration;

/// What the terminal sends next, or `None` when nothing came within `wait`.
#[expect(
    clippy::disallowed_methods,
    reason = "the one place that reads the keyboard"
)]
pub fn next_event(wait: Duration) -> io::Result<Option<Event>> {
    if event::poll(wait)? {
        event::read().map(Some)
    } else {
        Ok(None)
    }
}
