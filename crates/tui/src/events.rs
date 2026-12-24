// SPDX-License-Identifier: GPL-3.0-or-later

use crossterm::event::{self, Event};
use std::time::Duration;
use tokio::sync::mpsc;

pub enum AppEvent {
    Terminal(Event),
    DbPoll,
    Tick,
}

#[expect(
    clippy::disallowed_methods,
    reason = "the one place that reads the keyboard"
)]
pub fn spawn_input_task(tx: mpsc::Sender<AppEvent>) {
    std::thread::spawn(move || {
        loop {
            if event::poll(Duration::from_millis(50)).unwrap_or(false)
                && let Ok(ev) = event::read()
                && tx.blocking_send(AppEvent::Terminal(ev)).is_err()
            {
                break;
            }
        }
    });
}
