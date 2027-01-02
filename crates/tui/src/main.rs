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
    paths,
};
use ma_veille_tui::{
    app::{App, Reload},
    events::next_event,
    theme::{ThemeMode, themes_readable_on},
    ui::{self, View},
};
use ratatui::{Terminal, backend::CrosstermBackend, style::Color};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};
use terminal_colorsaurus::{QueryOptions, background_color};

fn main() -> Result<()> {
    // Before the config and the database: --version and --help need neither.
    clap::command!("ma-veille").get_matches();

    let config_path = paths::config_path().context("Could not determine config directory")?;
    let config = Config::load().map_err(|e| match e {
        ConfigError::Mistake(where_and_what) => anyhow!("config.toml: {where_and_what}"),
        e => e.into(),
    })?;
    let db = Db::open()?;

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

    app.set_feeds(config.feeds);

    // Initial load
    reload_items(&db, &mut app);

    let view = View::new(true_color);
    let result = run_loop(&mut terminal, view, &mut app, &db, &config_path);

    let _ = terminal.show_cursor();
    ratatui::restore();

    // Once the screen is back, so that a failure is shown.
    let saved = config::save_look(&config_path, &look_at_start, &app.look);
    result.and(saved.context("Theme not saved"))
}

/// How often the database and config.toml are looked at for changes.
const RELOAD_EVERY: Duration = Duration::from_secs(5);
/// How often the screen is drawn while something on it is about to go away.
const REDRAW_EVERY: Duration = Duration::from_millis(200);

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    mut view: View,
    app: &mut App,
    db: &Db,
    config_path: &Path,
) -> Result<()> {
    let mut next_reload = Instant::now() + RELOAD_EVERY;
    let mut loaded = None;
    loop {
        // Asked before drawing: what is gone by then is drawn once more, without it.
        let fades = app.fades();
        terminal.draw(|f| ui::draw(f, app, &mut view))?;

        let mut wait = next_reload.saturating_duration_since(Instant::now());
        if fades {
            wait = wait.min(REDRAW_EVERY);
        }
        if let Some(event) = next_event(wait)?
            && input::handle(event, app, db, config_path)
        {
            return Ok(());
        }
        if Instant::now() >= next_reload {
            reload_if_changed(db, app, config_path, &mut loaded);
            next_reload = Instant::now() + RELOAD_EVERY;
        }
    }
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

/// Reads the items again if the database or the feeds of config.toml changed since the last
/// time, when the database was at the version `loaded`.
fn reload_if_changed(db: &Db, app: &mut App, config_path: &Path, loaded: &mut Option<(i64, u64)>) {
    let feeds = app.configured_feeds.clone();
    // Mid-save, the last good list stays.
    if let Some(feeds) = reread_feeds(config_path) {
        app.set_feeds(feeds);
    }
    // Asked before the items are read: what is written meanwhile is read next time.
    let version = db.version().ok();
    if version.is_none()
        || version != *loaded
        || app.configured_feeds != feeds
        || app.reload_error.is_some()
    {
        reload_items(db, app);
        *loaded = version;
    }
}

fn reload_items(db: &Db, app: &mut App) {
    app.apply_reload(Reload::read(db, app.show_read));
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
