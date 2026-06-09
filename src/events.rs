use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use std::time::Duration;
use tokio::sync::mpsc;

pub enum AppEvent {
    Terminal(Event),
    DbPoll,
    Tick,
}

pub async fn next_event(rx: &mut mpsc::Receiver<AppEvent>) -> Option<AppEvent> {
    rx.recv().await
}

pub fn spawn_input_task(tx: mpsc::Sender<AppEvent>) {
    std::thread::spawn(move || loop {
        if event::poll(Duration::from_millis(50)).unwrap_or(false) {
            if let Ok(ev) = event::read() {
                if tx.blocking_send(AppEvent::Terminal(ev)).is_err() {
                    break;
                }
            }
        }
    });
}

pub fn is_quit(ev: &Event) -> bool {
    matches!(
        ev,
        Event::Key(k) if k.code == KeyCode::Char('q') && k.modifiers.is_empty()
    )
}

pub fn is_ctrl_c(ev: &Event) -> bool {
    matches!(
        ev,
        Event::Key(k) if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL)
    )
}
