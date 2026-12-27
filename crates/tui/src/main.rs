// SPDX-License-Identifier: GPL-3.0-or-later

// The screen is stderr too: errors go to the status bar.
#![deny(clippy::print_stderr)]
#![cfg_attr(
    test,
    expect(clippy::disallowed_methods, reason = "tests build items dated now")
)]

mod input;

use anyhow::{Context, Result, anyhow};
use ma_veille_core::{
    config::{self, Config, ConfigError, FeedConfig},
    db::Db,
};
use ma_veille_tui::{
    app::{App, Reload},
    events::{AppEvent, spawn_input_task},
    theme::{ThemeMode, themes_readable_on},
    ui::{self, View},
};
use ratatui::{Terminal, backend::CrosstermBackend, style::Color};
use std::io;
use std::path::Path;
use std::time::Duration;
use terminal_colorsaurus::{QueryOptions, background_color};
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<()> {
    // Before the config and the database: --version and --help need neither.
    clap::command!("ma-veille").get_matches();

    let config_path = config::config_path().context("Could not determine config directory")?;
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
    app.status_message = theme_warning.or(background_warning);
    let look_at_start = app.look.clone();

    // Input task: crossterm events → channel. Not before the terminal was asked for its
    // background: it would take the answer for key presses.
    spawn_input_task(tx.clone());

    app.set_feeds(config.feeds);

    // Initial load
    reload_items(&db, &mut app);

    let view = View::new(true_color);
    let result = run_loop(&mut terminal, view, &mut app, &mut rx, &db, &config_path).await;

    let _ = terminal.show_cursor();
    ratatui::restore();

    // Once the screen is back, so that a failure is shown.
    let saved = config::save_look(&config_path, &look_at_start, &app.look);
    result.and(saved.context("Theme not saved"))
}

async fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    mut view: View,
    app: &mut App,
    rx: &mut mpsc::Receiver<AppEvent>,
    db: &Db,
    config_path: &Path,
) -> Result<()> {
    loop {
        terminal.draw(|f| ui::draw(f, app, &mut view))?;

        let Some(event) = rx.recv().await else { break };

        match event {
            AppEvent::DbPoll => {
                // Follows config.toml edits; mid-save, the last good list stays.
                if let Some(feeds) = reread_feeds(config_path) {
                    app.set_feeds(feeds);
                }
                reload_items(db, app);
            }
            AppEvent::Tick => {}
            AppEvent::Terminal(ev) => {
                if input::handle(ev, app, db, config_path) {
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

/// The feeds of config.toml as saved now, or `None` while it is being saved: an editor
/// renames it away or truncates it before writing, and a missing, empty or unparsable
/// file must not read as "no feed", which would hide every feed until the next poll.
fn reread_feeds(path: &Path) -> Option<Vec<FeedConfig>> {
    let text = std::fs::read_to_string(path).ok()?;
    if text.trim().is_empty() {
        return None;
    }
    let config: Config = text.parse().ok()?;
    Some(config.feeds)
}

fn reload_items(db: &Db, app: &mut App) {
    app.apply_reload(Reload::read(db, app.show_read));
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
