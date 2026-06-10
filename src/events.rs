use crossterm::event::{self, Event};
use std::time::Duration;
use tokio::sync::mpsc;

pub enum AppEvent {
    Terminal(Event),
    DbPoll,
    Tick,
    /// Sent by the add-feed background task when the one-shot fetch completes.
    /// `true` = items fetched successfully, `false` = fetch failed.
    FeedFetched(bool),
}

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
