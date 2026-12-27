// SPDX-License-Identifier: GPL-3.0-or-later

//! What each key does: it calls `App`, then writes what the user decided to the database or
//! to config.toml.

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ma_veille_core::{config, db::Db};
use ma_veille_tui::app::{AddFeedState, App, FeedRemoval, Focus, web_address};
use std::io;
use std::path::Path;

use crate::reload_items;

/// Applies a key press to `app`; `true` when it quits.
pub fn handle(ev: Event, app: &mut App, db: &Db, config_path: &Path) -> bool {
    let Event::Key(key) = ev else { return false };
    // Windows also reports that a key is released: only its press acts.
    if key.kind == KeyEventKind::Release {
        return false;
    }

    // A status message explains the previous key press only
    app.status_message = None;
    app.confirmation = None;

    // Ctrl+C quits from every mode, so it is checked before any of them takes the key
    if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return true;
    }

    if matches!(key.code, KeyCode::Char(_)) && !is_text(key.modifiers) {
        return false;
    }

    // The Add Feed modal opens over the Feeds window.
    if app.show_help {
        handle_help_input(key, app);
    } else if app.add_feed.active {
        handle_add_feed_input(key, app, db, config_path);
    } else if app.feeds_window.is_some() {
        handle_feeds_input(key, app, db, config_path);
    } else if app.filtering {
        handle_filter_input(key, app);
    } else {
        return handle_panels_input(key, app, db);
    }
    false
}

/// Only closes the help overlay or scrolls it.
fn handle_help_input(key: KeyEvent, app: &mut App) {
    match key.code {
        KeyCode::Char('?') | KeyCode::Esc => {
            app.show_help = false;
            app.help_scroll = 0;
        }
        KeyCode::Char('j') | KeyCode::Down => {
            app.help_scroll = app.help_scroll.saturating_add(1);
        }
        KeyCode::Char('k') | KeyCode::Up => {
            app.help_scroll = app.help_scroll.saturating_sub(1);
        }
        _ => {}
    }
}

fn handle_filter_input(key: KeyEvent, app: &mut App) {
    match key.code {
        KeyCode::Esc => {
            app.filtering = false;
            app.edit_filter(String::clear);
        }
        KeyCode::Enter => {
            app.filtering = false;
        }
        KeyCode::Backspace => {
            app.edit_filter(|text| {
                text.pop();
            });
        }
        KeyCode::Char(c) => {
            app.edit_filter(|text| text.push(c));
        }
        _ => {}
    }
}

/// The keys of the three panels; `true` when the key quits.
fn handle_panels_input(key: KeyEvent, app: &mut App, db: &Db) -> bool {
    match key.code {
        KeyCode::Char('q') => return true,
        KeyCode::Tab => {
            app.focus = match app.focus {
                Focus::Sources => Focus::Items,
                Focus::Items => Focus::Detail,
                Focus::Detail => Focus::Sources,
            };
        }
        KeyCode::Char('j') | KeyCode::Down => match app.focus {
            Focus::Items => app.next_item(),
            Focus::Sources => app.next_source(),
            Focus::Detail => app.detail_scroll = app.detail_scroll.saturating_add(1),
        },
        KeyCode::Char('k') | KeyCode::Up => match app.focus {
            Focus::Items => app.prev_item(),
            Focus::Sources => app.prev_source(),
            Focus::Detail => app.detail_scroll = app.detail_scroll.saturating_sub(1),
        },
        KeyCode::Char('g') => match app.focus {
            Focus::Items => app.jump_top(),
            Focus::Sources => app.source_row = 0,
            Focus::Detail => app.detail_scroll = 0,
        },
        KeyCode::Char('G') => match app.focus {
            Focus::Items => app.jump_bottom(),
            Focus::Sources => app.last_source(),
            // Brought back to the last line when drawn.
            Focus::Detail => app.detail_scroll = u16::MAX,
        },
        KeyCode::Char('r') => {
            if let Some(item) = app.selected_item() {
                let id = item.id;
                let new_read = !item.read;
                // Shown as changed only once stored: the next poll would revert it.
                match db.mark_read(id, new_read) {
                    Ok(()) => app.set_read(id, new_read),
                    Err(e) => app.status_message = Some(format!("Read state not saved: {e}")),
                }
            }
        }
        KeyCode::Char('u') => {
            app.show_read = !app.show_read;
            reload_items(db, app);
        }
        KeyCode::Char('T') => {
            app.look.theme = app.look.theme.toggle();
        }
        KeyCode::Char('b') => app.toggle_terminal_background(),
        KeyCode::Char('d') => {
            app.relative_dates = !app.relative_dates;
        }
        KeyCode::Char('h') => {
            if app.focus == Focus::Sources
                && let Some(name) = app.selected_sidebar_source().map(str::to_string)
            {
                app.toggle_hidden(&name);
            }
        }
        KeyCode::Char('?') => {
            app.show_help = true;
        }
        KeyCode::Char('/') => {
            app.filtering = true;
            app.edit_filter(String::clear);
        }
        KeyCode::Esc => {
            app.edit_filter(String::clear);
        }
        KeyCode::Char('o') => open_selected_url(app),
        KeyCode::Enter => match app.focus {
            Focus::Sources => {
                app.filter_on_selected_source();
            }
            Focus::Items => open_selected_url(app),
            Focus::Detail => {}
        },
        KeyCode::Char('+') => {
            app.add_feed = AddFeedState::open();
        }
        KeyCode::Char('f') => app.open_feeds_window(),
        _ => {}
    }

    false
}

/// Open the selected item's URL in the system's default handler. Only a web page: item URLs
/// come from third-party feeds, and the system opener hands any scheme to its registered
/// handler (file:, smb:, ms-msdt:, …).
fn open_selected_url(app: &mut App) {
    let Some(item) = app.selected_item() else {
        return;
    };
    let Some(url) = item.url.clone() else {
        app.status_message = Some("This item has no link".to_string());
        return;
    };
    let Some(url) = web_address(&url) else {
        app.status_message = Some("Not opened: not a web address".to_string());
        return;
    };
    if let Err(e) = launch(url.as_str()) {
        app.status_message = Some(format!("Could not open link: {e}"));
    }
}

/// Hand a URL to the system opener: `open` on macOS, `xdg-open` (or a fallback)
/// on Linux, ShellExecuteExW on Windows. Detached, so it neither blocks the TUI
/// nor leaves a zombie process.
#[cfg(not(test))]
fn launch(url: &str) -> io::Result<()> {
    open::that_detached(url)
}

#[cfg(test)]
thread_local! {
    /// URLs passed to `launch` by the current test, which never spawns a process.
    static LAUNCHED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// When set, `launch` fails with this error, as a missing opener would.
    static LAUNCH_ERROR: std::cell::Cell<Option<io::ErrorKind>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn launch(url: &str) -> io::Result<()> {
    LAUNCHED.with(|l| l.borrow_mut().push(url.to_string()));
    match LAUNCH_ERROR.with(|e| e.get()) {
        Some(kind) => Err(io::Error::new(kind, "simulated launcher failure")),
        None => Ok(()),
    }
}

/// Whether a key with these modifiers types its character: Ctrl or Alt alone makes a
/// command (Ctrl+U, Alt+B…), never text. Both together are AltGr, which Windows reports
/// as Ctrl+Alt: that is how `@`, `~` or `{` are typed on AZERTY and other layouts.
fn is_text(modifiers: KeyModifiers) -> bool {
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    !modifiers.intersects(ctrl_alt) || modifiers.contains(ctrl_alt)
}

fn handle_feeds_input(key: KeyEvent, app: &mut App, db: &Db, config_path: &Path) {
    let Some(window) = &mut app.feeds_window else {
        return;
    };
    if let Some(removal) = &mut window.removal {
        match key.code {
            KeyCode::Esc => window.removal = None,
            // Without items to delete, the box is not shown.
            KeyCode::Char(' ') if removal.items > 0 => {
                removal.delete_items = !removal.delete_items;
            }
            KeyCode::Enter => {
                if let Some(removal) = window.removal.take() {
                    remove_feed(&removal, app, db, config_path);
                }
            }
            _ => {}
        }
        return;
    }
    match key.code {
        KeyCode::Esc | KeyCode::Char('f') => app.feeds_window = None,
        KeyCode::Char('j') | KeyCode::Down => app.next_feed(),
        KeyCode::Char('k') | KeyCode::Up => app.prev_feed(),
        KeyCode::Char('+') => app.add_feed = AddFeedState::open(),
        KeyCode::Char('x') => app.ask_feed_removal(),
        KeyCode::Char('p') => pause_selected_feed(app, db, config_path),
        KeyCode::Enter => app.show_selected_feed(),
        _ => {}
    }
}

/// Pauses the feed the Feeds window is on, or resumes it: the daemon sees the file change.
fn pause_selected_feed(app: &mut App, db: &Db, config_path: &Path) {
    let Some(feed) = app.selected_feed().cloned() else {
        return;
    };
    match config::set_feed_enabled(config_path, &feed, !feed.enabled) {
        Ok(config) => {
            app.set_feeds(config.feeds);
            let done = if feed.enabled { "paused" } else { "resumed" };
            app.confirm(format!("{} {done}", feed.name));
            reload_items(db, app); // the file may have changed by hand too
        }
        Err(e) => app.status_message = Some(format!("Not saved: {e}")),
    }
}

fn remove_feed(removal: &FeedRemoval, app: &mut App, db: &Db, config_path: &Path) {
    let name = &removal.feed.name;
    // The file may have changed while the removal waited to be confirmed.
    let name_stays = match config::remove_feed(config_path, &removal.feed) {
        Ok(config) => {
            let stays = config.feeds.iter().any(|feed| feed.name == *name);
            app.set_feeds(config.feeds);
            stays
        }
        Err(e) => {
            app.status_message = Some(format!("Not removed: {e}"));
            return;
        }
    };
    app.confirm(format!("{name} removed"));
    // Once the feed is out of the config: the daemon would store its items again.
    if removal.delete_items {
        let failed = if name_stays {
            Some("another feed has this name".to_string())
        } else {
            db.delete_feed_items(name).err().map(|e| e.to_string())
        };
        app.status_message =
            failed.map(|reason| format!("{name} removed, but not its items: {reason}"));
    }
    reload_items(db, app);
}

fn handle_add_feed_input(key: KeyEvent, app: &mut App, db: &Db, config_path: &Path) {
    match key.code {
        KeyCode::Esc => {
            app.add_feed = AddFeedState::default();
        }
        KeyCode::Tab => {
            app.add_feed.switch_field();
        }
        KeyCode::Backspace => {
            app.add_feed.active_input_mut().pop();
            app.add_feed.error = None;
        }
        KeyCode::Char(c) => {
            app.add_feed.active_input_mut().push(c);
            app.add_feed.error = None;
        }
        KeyCode::Enter => {
            let Some((name, url)) = app.submit_new_feed() else {
                return;
            };
            // The daemon sees the file change and fetches the new feed at once.
            match config::add_feed(config_path, &name, &url) {
                Ok(config) => {
                    app.set_feeds(config.feeds);
                    app.select_feed(&name, &url);
                    app.add_feed = AddFeedState::default();
                    // Enter pressed once too often must not open the selected article.
                    app.focus = Focus::Sources;
                    app.confirm(format!("{name} added"));
                    reload_items(db, app); // it may have items from before
                }
                Err(e) => app.add_feed.error = Some(format!("Not saved: {e}")),
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
