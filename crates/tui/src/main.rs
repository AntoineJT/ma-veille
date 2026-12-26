// SPDX-License-Identifier: GPL-3.0-or-later

// The screen is stderr too: errors go to the status bar.
#![deny(clippy::print_stderr)]
#![cfg_attr(
    test,
    expect(clippy::disallowed_methods, reason = "tests build items dated now")
)]

use anyhow::{Context, Result, anyhow};
use crossterm::event::{KeyCode, KeyEventKind, KeyModifiers};
use ma_veille_core::{
    config::{self, Config, ConfigError},
    db::Db,
};
use ma_veille_tui::{
    app::{AddFeedField, AddFeedState, App, Focus, Reload},
    events::{AppEvent, spawn_input_task},
    theme::{ThemeMode, themes_readable_on},
    ui,
};
use ratatui::{Terminal, backend::CrosstermBackend, style::Color};
use std::io;
use std::time::Duration;
use terminal_colorsaurus::{QueryOptions, background_color};
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<()> {
    // Before the config and the database: --version and --help need neither.
    clap::command!("ma-veille").get_matches();

    let config = Config::load().map_err(|e| match e {
        ConfigError::Mistake(where_and_what) => anyhow!("config.toml: {where_and_what}"),
        e => e.into(),
    })?;
    let db = Db::open()?;

    let (tx, mut rx) = mpsc::channel::<AppEvent>(256);

    // DB poll timer: reload items periodically
    let tx_poll = tx.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        loop {
            interval.tick().await;
            let _ = tx_poll.send(AppEvent::DbPoll).await;
        }
    });

    // UI tick for smooth rendering
    let tx_tick = tx.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(200));
        loop {
            interval.tick().await;
            let _ = tx_tick.send(AppEvent::Tick).await;
        }
    });

    // Raw mode and the alternate screen, plus a panic hook that restores both before
    // the panic message prints: without it a panic left the shell unusable.
    let mut terminal = match ratatui::try_init() {
        Ok(terminal) => terminal,
        Err(e) => {
            ratatui::restore(); // undo whatever part of the setup succeeded
            return Err(e.into());
        }
    };

    let (theme, theme_warning) = configured_theme(&config.app.theme);
    let mut app = App::new(config.app.show_read, theme);
    // Terminals with 24-bit color say so in COLORTERM; the others get the nearest
    // of the 256 xterm colors, which RGB sequences would otherwise garble.
    // Windows' own terminals all have it since Windows 10, without saying so.
    let true_color = cfg!(windows)
        || matches!(
            std::env::var("COLORTERM").as_deref(),
            Ok("truecolor" | "24bit")
        );
    let (terminal_background, background_warning) =
        configured_terminal_background(&config.app.terminal_background, ask_terminal_background);
    app.terminal_background = terminal_background;
    app.look.backgrounds = config.app.backgrounds.clone();
    app.set_theme(theme, true_color);
    app.status_message = theme_warning.or(background_warning);
    let look_at_start = app.look.clone();

    // Input task: crossterm events → channel. Not before the terminal was asked for its
    // background: it would take the answer for key presses.
    spawn_input_task(tx.clone());

    app.configured_feeds = Some(configured_feed_names(&config));

    // Initial load
    reload_items(&db, &mut app);

    let result = run_loop(&mut terminal, &mut app, &mut rx, &db).await;

    let _ = terminal.show_cursor();
    ratatui::restore();

    // Once the screen is back, so that a failure is shown.
    let saved = match config::config_path() {
        Some(path) => config::save_look(&path, &look_at_start, &app.look),
        None => Ok(()),
    };
    result.and(saved.context("Theme not saved"))
}

async fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    rx: &mut mpsc::Receiver<AppEvent>,
    db: &Db,
) -> Result<()> {
    loop {
        terminal.draw(|f| ui::draw(f, app))?;

        let Some(event) = rx.recv().await else { break };

        match event {
            AppEvent::DbPoll => {
                // Follows config.toml edits; mid-save, the last good list stays.
                if let Some(names) = config::config_path().and_then(|p| reread_feed_names(&p)) {
                    app.configured_feeds = Some(names);
                }
                reload_items(db, app);
                // Close the add-feed modal once the daemon has picked up the new
                // feed (signalled by the next DbPoll after a successful config write).
                app.add_feed.close_if_confirmed();
            }
            AppEvent::Tick => {}
            AppEvent::Terminal(ev) => {
                if handle_input(ev, app, db) {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// The theme named in config.toml, or dark with a message for the status bar when
/// the name is unknown: a typo must not pass for a choice.
fn configured_theme(name: &str) -> (ThemeMode, Option<String>) {
    match ThemeMode::from_name(name) {
        Some(theme) => (theme, None),
        None => (
            ThemeMode::Dark,
            Some(format!(
                "Unknown theme \"{name}\" in config.toml, using dark ({})",
                ThemeMode::ALL.map(ThemeMode::name).join(" | ")
            )),
        ),
    }
}

/// The terminal's background color, or `None` when it does not say. Waits for the answer,
/// a few milliseconds locally and a second at most. It comes back through the keyboard:
/// ask before anything reads that, or it would be taken for key presses.
fn ask_terminal_background() -> Option<Color> {
    let color = background_color(QueryOptions::default()).ok()?;
    let (r, g, b) = color.scale_to_8bit();
    Some(Color::Rgb(r, g, b))
}

/// The themes to draw on the terminal's background, from what config.toml says it is, or
/// none with a message for the status bar when that is not a known value. `ask` gets its
/// color from the terminal, for "auto" only.
fn configured_terminal_background(
    value: &str,
    ask: impl FnOnce() -> Option<Color>,
) -> (Vec<ThemeMode>, Option<String>) {
    match value {
        "off" => (Vec::new(), None),
        "dark" => (vec![ThemeMode::Dark, ThemeMode::Nineties], None),
        "light" => (vec![ThemeMode::Light], None),
        // Silent without an answer: this is the default, so nobody asked for it.
        "auto" => (ask().map(themes_readable_on).unwrap_or_default(), None),
        _ => (
            Vec::new(),
            Some(format!(
                "Unknown terminal_background \"{value}\" in config.toml (auto | off | dark | light)"
            )),
        ),
    }
}

/// Every feed of the config, enabled or not: a disabled feed is paused, not removed.
fn configured_feed_names(config: &Config) -> std::collections::HashSet<String> {
    config.feeds.iter().map(|f| f.name.clone()).collect()
}

/// The feeds of config.toml as saved now, or `None` while it is being saved: an editor
/// renames it away or truncates it before writing, and a missing, empty or unparsable
/// file must not read as "no feed", which would hide every feed until the next poll.
fn reread_feed_names(path: &std::path::Path) -> Option<std::collections::HashSet<String>> {
    let text = std::fs::read_to_string(path).ok()?;
    if text.trim().is_empty() {
        return None;
    }
    let config: Config = toml::from_str(&text).ok()?;
    Some(configured_feed_names(&config))
}

fn reload_items(db: &Db, app: &mut App) {
    app.apply_reload(Reload::read(db, app.show_read));
}

fn handle_input(ev: crossterm::event::Event, app: &mut App, db: &Db) -> bool {
    use crossterm::event::Event;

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

    // Help overlay: only closing and scrolling are active
    if app.show_help {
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
        return false;
    }

    // Add-feed modal
    if app.add_feed.active {
        handle_add_feed_input(key, app);
        return false;
    }

    // Filter mode input
    if app.filtering {
        match key.code {
            KeyCode::Esc => {
                app.filtering = false;
                app.filter_text.clear();
            }
            KeyCode::Enter => {
                app.filtering = false;
            }
            KeyCode::Backspace => {
                app.filter_text.pop();
            }
            KeyCode::Char(c) if is_text(key.modifiers) => {
                app.filter_text.push(c);
            }
            _ => {}
        }
        return false;
    }

    // Quit
    if key.code == KeyCode::Char('q') && key.modifiers.is_empty() {
        return true;
    }

    match key.code {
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
        KeyCode::Char('g') => app.jump_top(),
        KeyCode::Char('G') => app.jump_bottom(),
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
            app.set_theme(app.look.theme.toggle(), app.true_color);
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
            app.filter_text.clear();
        }
        KeyCode::Esc => {
            app.filter_text.clear();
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
        _ => {}
    }

    false
}

/// Open the selected item's URL in the system's default handler.
fn open_selected_url(app: &mut App) {
    let Some(url) = app.selected_item().and_then(|item| item.url.clone()) else {
        return;
    };
    if !is_web_url(&url) {
        app.status_message = Some("Not opened: only http and https links are".to_string());
        return;
    }
    if let Err(e) = launch(&url) {
        app.status_message = Some(format!("Could not open link: {e}"));
    }
}

/// Item URLs come from third-party feeds, and the system opener hands any
/// scheme to its registered handler (file:, smb:, ms-msdt:, …): only web pages
/// are opened. The scheme is case-insensitive (RFC 3986); nothing is trimmed.
fn is_web_url(url: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme))
    })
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

fn handle_add_feed_input(key: crossterm::event::KeyEvent, app: &mut App) {
    let code = key.code;
    // Once confirmed, the modal only waits for the next DB poll to close:
    // a second Enter would append the same feed again.
    if app.add_feed.status.is_some() {
        if code == KeyCode::Esc {
            app.add_feed = AddFeedState::default();
        }
        return;
    }
    match code {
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
        KeyCode::Char(c) if is_text(key.modifiers) => {
            app.add_feed.active_input_mut().push(c);
            app.add_feed.error = None;
        }
        KeyCode::Enter => {
            // Move to name field if still on URL
            if app.add_feed.field == AddFeedField::Url {
                if app.add_feed.url.is_empty() {
                    app.add_feed.error = Some("URL is required".to_string());
                    return;
                }
                app.add_feed.switch_field();
                return;
            }
            // Confirm
            let url = app.add_feed.url.trim().to_string();
            let name = app.add_feed.name.trim().to_string();
            if url.is_empty() {
                app.add_feed.error = Some("URL is required".to_string());
                app.add_feed.field = AddFeedField::Url;
                return;
            }
            let name = if name.is_empty() { url.clone() } else { name };

            match config::append_feed(&name, &url) {
                Err(e) => {
                    app.add_feed.error = Some(format!("Could not save: {}", e));
                }
                Ok(()) => {
                    // Daemon will detect the config change via its file watcher
                    // and poll the new feed immediately. Modal closes on next DbPoll.
                    app.add_feed.status = Some(format!("\"{}\" added", name));
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
