// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use crossterm::event::{KeyCode, KeyModifiers};
use ma_veille::models::SourceKind;
use ma_veille::{
    app::{
        AddFeedField, AddFeedState, App, Focus, HIGHLIGHT_DURATION_MS, Palette, SidebarEntry,
        ThemeMode,
    },
    config::{self, Config},
    db::Db,
    events::{AppEvent, spawn_input_task},
    ui,
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::io;
use std::time::Duration;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<()> {
    if ma_veille::version_requested(std::env::args()) {
        println!("ma-veille {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let config = Config::load()?;
    let db = Db::open()?;

    let (tx, mut rx) = mpsc::channel::<AppEvent>(256);

    // Input task: crossterm events → channel
    let tx_input = tx.clone();
    spawn_input_task(tx_input);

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
    app.status_message = theme_warning;
    // Terminals with 24-bit color say so in COLORTERM; the others get the nearest
    // of the 256 xterm colors, which RGB sequences would otherwise garble.
    app.true_color = matches!(
        std::env::var("COLORTERM").as_deref(),
        Ok("truecolor" | "24bit")
    );
    app.palette = Palette::for_terminal(theme, app.true_color);
    app.configured_feeds = Some(configured_feed_names(&config));

    // Initial load
    reload_items(&db, &mut app);

    let result = run_loop(&mut terminal, &mut app, &mut rx, &db).await;

    let _ = terminal.show_cursor();
    ratatui::restore();

    result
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

/// Every feed of the config, enabled or not: a disabled feed is paused, not removed.
/// The theme named in config.toml, or dark with a message for the status bar when
/// the name is unknown: a typo must not pass for a choice.
fn configured_theme(name: &str) -> (ThemeMode, Option<String>) {
    match ThemeMode::from_name(name) {
        Some(theme) => (theme, None),
        None => (
            ThemeMode::Dark,
            Some(format!(
                "Unknown theme \"{name}\" in config.toml, using dark (dark | light | 90s | neon)"
            )),
        ),
    }
}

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

fn build_sidebar_entries(rss: &[String], builtins: &[String]) -> Vec<SidebarEntry> {
    let mut entries = vec![SidebarEntry::All];
    if !rss.is_empty() {
        entries.push(SidebarEntry::Header("─ Feeds".to_string()));
        entries.extend(rss.iter().map(|s| SidebarEntry::Source(s.clone())));
    }
    if !builtins.is_empty() {
        entries.push(SidebarEntry::Header("─ Built-in".to_string()));
        entries.extend(builtins.iter().map(|s| SidebarEntry::Builtin(s.clone())));
    }
    entries
}

/// Identifies a sidebar entry across rebuilds of the list.
fn sidebar_key(entry: &SidebarEntry) -> (u8, String) {
    match entry {
        SidebarEntry::All => (0, String::new()),
        SidebarEntry::Header(h) => (1, h.clone()),
        SidebarEntry::Source(n) => (2, n.clone()),
        SidebarEntry::Builtin(n) => (3, n.clone()),
    }
}

fn reload_items(db: &Db, app: &mut App) {
    // Read before the items: one the daemon inserts in between stays newer than it,
    // so it is highlighted on the next poll instead of never.
    let newest_id = db.max_item_id().ok().flatten();
    // Always load all items — source filtering is applied in-memory by filtered_items()
    match db.load_items(app.show_read, None) {
        Ok(items) => app.items = items,
        Err(e) => app.status_message = Some(format!("Could not load items: {e}")),
    }

    match db.source_counts() {
        Ok(counts) => app.source_counts = counts,
        Err(e) => app.status_message = Some(format!("Could not count items: {e}")),
    }
    // Highlight sources that gained new items (skipped on first load). Before hiding
    // removed feeds: a feed added back to the config brings old items, not new ones.
    app.apply_highlights(newest_id);

    // Feeds removed from config.toml are not shown; their items stay in the DB.
    // Built-in sources (Homebrew) have no [[feeds]] entry and are always shown.
    if let Some(configured) = &app.configured_feeds {
        app.items
            .retain(|i| i.kind != SourceKind::Rss || configured.contains(&i.source_name));
    }
    // Expire old highlight entries
    app.highlight_sources
        .retain(|_, t| t.elapsed().as_millis() < HIGHLIGHT_DURATION_MS);
    match db.source_names_by_kind() {
        Ok((mut rss, builtins)) => {
            if let Some(configured) = &app.configured_feeds {
                rss.retain(|name| configured.contains(name));
                app.source_counts
                    .retain(|name, _| configured.contains(name) || builtins.contains(name));
            }
            // The list is rebuilt in alphabetical order, so a new source can shift
            // the selected one: keep the cursor on the same entry, not the same row.
            let selected = app
                .sources_state
                .selected()
                .and_then(|i| app.sidebar_entries.get(i))
                .map(sidebar_key);
            app.sidebar_entries = build_sidebar_entries(&rss, &builtins);
            if let Some(i) = selected.and_then(|key| {
                app.sidebar_entries
                    .iter()
                    .position(|e| sidebar_key(e) == key)
            }) {
                app.sources_state.select(Some(i));
            } else if let Some(i) = app.sources_state.selected() {
                // The selected source is gone: stay on the same row, within the list.
                app.sources_state
                    .select(Some(i.min(app.sidebar_entries.len().saturating_sub(1))));
            }
            // A filter on a source no longer listed would show an empty list.
            if app
                .source_filter
                .as_ref()
                .is_some_and(|f| !rss.contains(f) && !builtins.contains(f))
            {
                app.source_filter = None;
            }
            app.rss_sources = rss;
            app.builtins = builtins;
        }
        Err(e) => app.status_message = Some(format!("Could not load sources: {e}")),
    }
    // Keep selection in bounds after reload
    let len = app.filtered_items().len();
    if len == 0 {
        app.items_state.select(None);
    } else {
        match app.items_state.selected() {
            None => app.items_state.select(Some(0)),
            Some(i) if i >= len => app.items_state.select(Some(len - 1)),
            Some(_) => {}
        }
    }
}

fn handle_input(ev: crossterm::event::Event, app: &mut App, db: &Db) -> bool {
    use crossterm::event::Event;

    let Event::Key(key) = ev else { return false };

    // A status message explains the previous key press only
    app.status_message = None;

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
                    Ok(()) => {
                        if let Some(i) = app.items.iter_mut().find(|x| x.id == id) {
                            i.read = new_read;
                            // The counts come from the DB at each poll; follow at once.
                            if let Some((unread, _)) = app.source_counts.get_mut(&i.source_name) {
                                *unread = if new_read {
                                    unread.saturating_sub(1)
                                } else {
                                    *unread + 1
                                };
                            }
                        }
                    }
                    Err(e) => app.status_message = Some(format!("Read state not saved: {e}")),
                }
            }
        }
        KeyCode::Char('u') => {
            app.show_read = !app.show_read;
            reload_items(db, app);
        }
        KeyCode::Char('T') => {
            app.theme = app.theme.toggle();
            app.palette = Palette::for_terminal(app.theme, app.true_color);
        }
        KeyCode::Char('d') => {
            app.relative_dates = !app.relative_dates;
        }
        KeyCode::Char('h') => {
            if app.focus == Focus::Sources {
                let idx = app.sources_state.selected().unwrap_or(0);
                let name = match app.sidebar_entries.get(idx) {
                    Some(SidebarEntry::Source(n) | SidebarEntry::Builtin(n)) => Some(n.clone()),
                    _ => None,
                };
                if let Some(name) = name {
                    app.toggle_hidden(&name);
                    // Deselect source filter if we just hid the active one
                    if app.source_filter.as_deref() == Some(&name)
                        && app.hidden_sources.contains(&name)
                    {
                        app.source_filter = None;
                    }
                }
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
                let idx = app.sources_state.selected().unwrap_or(0);
                let selected_source = match app.sidebar_entries.get(idx) {
                    Some(SidebarEntry::All) => None,
                    Some(SidebarEntry::Source(name) | SidebarEntry::Builtin(name)) => {
                        Some(name.clone())
                    }
                    Some(SidebarEntry::Header(_)) | None => return false,
                };
                // Auto-unhide if source was hidden — selecting it implies intent to see it
                if let Some(ref name) = selected_source
                    && app.hidden_sources.contains(name.as_str())
                {
                    app.toggle_hidden(name);
                }
                app.source_filter = selected_source;
                app.focus = Focus::Items;
                app.jump_top();
                reload_items(db, app);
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
mod tests {
    use super::*;
    use crossterm::event::{Event, KeyEvent};
    use ma_veille::models::Item;
    use ratatui::backend::TestBackend;

    fn press(app: &mut App, db: &Db, code: KeyCode) -> bool {
        handle_input(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), app, db)
    }

    fn ctrl_c(app: &mut App, db: &Db) -> bool {
        handle_input(
            Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            app,
            db,
        )
    }

    fn type_text(app: &mut App, db: &Db, text: &str) {
        for c in text.chars() {
            press(app, db, KeyCode::Char(c));
        }
    }

    /// An in-memory DB holding one RSS item per title, all from source "A".
    fn db_with_titles(titles: &[&str]) -> Db {
        let db = Db::open_in_memory().unwrap();
        for (i, title) in titles.iter().enumerate() {
            db.insert_item_if_new(&Item {
                id: 0,
                guid: format!("guid-{}", i),
                source_name: "A".to_string(),
                title: title.to_string(),
                url: None,
                summary: None,
                published_at: None,
                fetched_at: chrono::Utc::now(),
                read: false,
                kind: SourceKind::Rss,
            })
            .unwrap();
        }
        db
    }

    fn loaded_app(db: &Db) -> App {
        let mut app = App::new(true, ThemeMode::Dark);
        reload_items(db, &mut app);
        app
    }

    /// Render one frame, as the main loop does before handling each event.
    fn render(app: &mut App) -> String {
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        terminal.draw(|f| ui::draw(f, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    // Regression: confirming the text filter with Enter kept it applied while
    // the Items title stopped showing it, so the list looked silently truncated.
    #[test]
    fn applied_text_filter_stays_visible_in_items_title() {
        let db = db_with_titles(&["Rust news", "Go news"]);
        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('/'));
        type_text(&mut app, &db, "rust");
        press(&mut app, &db, KeyCode::Enter);

        assert_eq!(app.filtered_items().len(), 1, "filter still applied");
        assert!(
            render(&mut app).contains("/ rust"),
            "the applied filter must be shown in the Items title"
        );
    }

    // Regression: Esc only cleared the filter while its input was open; once
    // confirmed with Enter, Esc did nothing despite the documented binding.
    #[test]
    fn esc_clears_an_applied_text_filter() {
        let db = db_with_titles(&["Rust news", "Go news"]);
        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('/'));
        type_text(&mut app, &db, "rust");
        press(&mut app, &db, KeyCode::Enter);
        press(&mut app, &db, KeyCode::Esc);

        assert_eq!(app.filter_text, "", "Esc must clear the applied filter");
        assert_eq!(app.filtered_items().len(), 2);
    }

    // Regression: the help overlay, the add-feed modal and the filter input
    // returned before the Ctrl+C check, so Ctrl+C could not quit there — and
    // typed a literal 'c' into the filter or the feed URL.
    #[test]
    fn ctrl_c_quits_from_every_mode() {
        let db = db_with_titles(&[]);

        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('/'));
        assert!(ctrl_c(&mut app, &db), "from the filter input");
        assert_eq!(app.filter_text, "", "Ctrl+C must not type a 'c'");

        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('+'));
        assert!(ctrl_c(&mut app, &db), "from the add-feed modal");
        assert_eq!(app.add_feed.url, "", "Ctrl+C must not type a 'c'");

        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('?'));
        assert!(ctrl_c(&mut app, &db), "from the help overlay");
    }

    // Regression: after a successful confirm the modal stays open until the
    // next DB poll (up to 5 s) and kept accepting input — a second Enter
    // appended the same feed to config.toml again.
    #[test]
    fn add_feed_modal_ignores_input_once_confirmed() {
        let db = db_with_titles(&[]);
        let mut app = loaded_app(&db);
        app.add_feed = AddFeedState::open();
        app.add_feed.url = "https://example.com/feed.xml".to_string();
        app.add_feed.name = "Example".to_string();
        app.add_feed.field = AddFeedField::Name;
        app.add_feed.status = Some("\"Example\" added".to_string());

        press(&mut app, &db, KeyCode::Char('x'));
        assert_eq!(
            app.add_feed.name, "Example",
            "typing ignored once confirmed"
        );
        press(&mut app, &db, KeyCode::Backspace);
        assert_eq!(
            app.add_feed.name, "Example",
            "Backspace ignored once confirmed"
        );
        press(&mut app, &db, KeyCode::Tab);
        assert_eq!(
            app.add_feed.field,
            AddFeedField::Name,
            "Tab ignored once confirmed"
        );
        assert!(
            app.add_feed.active,
            "the modal still closes on the next poll"
        );
    }

    // Regression: when the list went empty, ratatui cleared the selection, and
    // the next reload with items selected the *last* one instead of the first.
    #[test]
    fn reload_selects_first_item_after_list_was_empty() {
        let db = db_with_titles(&["one", "two", "three"]);
        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('/'));
        type_text(&mut app, &db, "nothing matches");
        render(&mut app); // ratatui clears the selection of an empty table
        assert_eq!(app.items_state.selected(), None);

        press(&mut app, &db, KeyCode::Esc);
        reload_items(&db, &mut app); // next DB poll
        assert_eq!(app.items_state.selected(), Some(0));
    }

    // ── Layout across terminal sizes ─────────────────────────────────────────

    /// Generate one test per terminal size, so each size passes or fails on its own.
    /// 80x24 is the smallest supported terminal.
    macro_rules! for_sizes {
        ($name:ident, |$w:ident, $h:ident| $body:block, $($case:ident: ($cw:expr, $ch:expr)),+ $(,)?) => {
            mod $name {
                use super::*;
                $(
                    #[test]
                    fn $case() {
                        let ($w, $h): (u16, u16) = ($cw, $ch);
                        $body
                    }
                )+
            }
        };
    }

    fn render_at(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| ui::draw(f, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    fn help_open(db: &Db) -> App {
        let mut app = loaded_app(db);
        press(&mut app, db, KeyCode::Char('?'));
        app
    }

    const NOTICE_FIRST: &str = "GPL-3.0-or-later.  ABSOLUTELY NO WARRANTY.";
    const NOTICE_LAST: &str = "under certain conditions.";

    for_sizes!(help_shows_the_version, |w, h| {
        let db = db_with_titles(&[]);
        let mut app = help_open(&db);
        let version = format!("ma-veille {}", env!("CARGO_PKG_VERSION"));
        assert!(render_at(&mut app, w, h).contains(&version), "{w}x{h}: version shown");
    }, min_80x24: (80, 24), mid_120x40: (120, 40), large_175x51: (175, 51));

    // Regression: the help overlay was clipped to the terminal height with no
    // way to scroll, so below 35 rows the GPL notice at its end was never shown.
    for_sizes!(help_notice_is_reachable_with_j, |w, h| {
        let db = db_with_titles(&[]);
        let mut app = help_open(&db);
        for _ in 0..50 {
            press(&mut app, &db, KeyCode::Char('j'));
        }
        let screen = render_at(&mut app, w, h);
        assert!(screen.contains(NOTICE_FIRST), "{w}x{h}: notice start reachable");
        assert!(screen.contains(NOTICE_LAST), "{w}x{h}: notice end reachable");
    }, min_80x24: (80, 24), mid_120x40: (120, 40), large_175x51: (175, 51));

    // Regression: same as above, with the arrow key instead of j.
    for_sizes!(help_notice_is_reachable_with_down_arrow, |w, h| {
        let db = db_with_titles(&[]);
        let mut app = help_open(&db);
        for _ in 0..50 {
            press(&mut app, &db, KeyCode::Down);
        }
        let screen = render_at(&mut app, w, h);
        assert!(screen.contains(NOTICE_LAST), "{w}x{h}: notice end reachable");
    }, min_80x24: (80, 24), mid_120x40: (120, 40));

    // A tall enough terminal shows the whole help at once.
    for_sizes!(help_fits_without_scrolling_on_tall_terminals, |w, h| {
        let db = db_with_titles(&[]);
        let mut app = help_open(&db);
        let screen = render_at(&mut app, w, h);
        assert!(screen.contains("Navigation"), "{w}x{h}: top shown");
        assert!(screen.contains(NOTICE_LAST), "{w}x{h}: bottom shown");
    }, mid_120x40: (120, 40), large_175x51: (175, 51));

    // Scrolling stops at the bottom: one k after overscrolling moves the view
    // at once instead of first unwinding the extra presses.
    #[test]
    fn help_scroll_stops_at_the_bottom() {
        let db = db_with_titles(&[]);
        let mut app = help_open(&db);
        for _ in 0..50 {
            press(&mut app, &db, KeyCode::Char('j'));
        }
        render_at(&mut app, 80, 24);
        press(&mut app, &db, KeyCode::Up);
        assert!(
            !render_at(&mut app, 80, 24).contains(NOTICE_LAST),
            "one step up from the bottom hides the last line"
        );
    }

    #[test]
    fn help_reopens_at_the_top() {
        let db = db_with_titles(&[]);
        let mut app = help_open(&db);
        for _ in 0..50 {
            press(&mut app, &db, KeyCode::Char('j'));
        }
        render_at(&mut app, 80, 24);
        press(&mut app, &db, KeyCode::Esc);
        press(&mut app, &db, KeyCode::Char('?'));
        assert!(
            render_at(&mut app, 80, 24).contains("Navigation"),
            "top shown again"
        );
    }

    // No screen may panic, even on a terminal far below the supported minimum.
    for_sizes!(screens_do_not_panic_on_tiny_terminals, |w, h| {
        let db = db_with_titles(&["one", "two"]);
        let mut app = loaded_app(&db);
        render_at(&mut app, w, h);
        press(&mut app, &db, KeyCode::Char('?'));
        render_at(&mut app, w, h);
        press(&mut app, &db, KeyCode::Esc);
        press(&mut app, &db, KeyCode::Char('+'));
        render_at(&mut app, w, h);
    }, tiny_40x10: (40, 10), minimal_1x1: (1, 1));

    /// The status bar is the screen's last row.
    fn status_row(app: &mut App, width: u16, height: u16) -> String {
        let screen: Vec<char> = render_at(app, width, height).chars().collect();
        let start = (height as usize - 1) * width as usize;
        screen[start..].iter().collect()
    }

    // Regression: the status bar is 152 columns wide and was cut at the
    // terminal's edge, so below that width its last hints, [?] Help and
    // [q] Quit, were the first to go.
    for_sizes!(status_bar_always_shows_help_and_quit, |w, h| {
        let db = db_with_titles(&["one"]);
        let mut app = loaded_app(&db);
        let status = status_row(&mut app, w, h);
        assert!(status.contains("[?] Help"), "{w}x{h}: {status:?}");
        assert!(status.contains("[q] Quit"), "{w}x{h}: {status:?}");
    }, min_80x24: (80, 24), mid_120x40: (120, 40), large_175x51: (175, 51));

    const STATUS_HINTS: [&str; 12] = [
        "[j/k] Navigate",
        "[Tab] Switch",
        "[o] Open",
        "[r] Read",
        "[u] Unread",
        "[h] Hide",
        "[+] Add feed",
        "[/] Filter",
        "[T] Theme (dark)",
        "[d] Dates (rel)",
        "[?] Help",
        "[q] Quit",
    ];

    // Hints are dropped whole, never cut in the middle: every segment of the
    // bar is one complete hint.
    for_sizes!(status_bar_never_cuts_a_hint, |w, h| {
        let db = db_with_titles(&["one"]);
        let mut app = loaded_app(&db);
        let status = status_row(&mut app, w, h);
        for segment in status.split("  ").map(str::trim).filter(|s| !s.is_empty()) {
            assert!(
                STATUS_HINTS.contains(&segment),
                "{w}x{h}: cut hint {segment:?} in {status:?}"
            );
        }
    }, min_80x24: (80, 24), mid_120x40: (120, 40), large_175x51: (175, 51));

    // A wide terminal still shows every hint.
    #[test]
    fn status_bar_shows_every_hint_when_wide_enough() {
        let db = db_with_titles(&["one"]);
        let mut app = loaded_app(&db);
        let status = status_row(&mut app, 175, 51);
        for hint in STATUS_HINTS {
            assert!(status.contains(hint), "missing {hint}: {status:?}");
        }
    }

    // ── Detail panel scrolling ───────────────────────────────────────────────

    /// An in-memory DB holding one item whose summary is `lines` numbered lines.
    fn db_with_long_summary(lines: usize) -> Db {
        let db = Db::open_in_memory().unwrap();
        // RSS summaries are HTML: a line break is <br>, a bare newline is a space.
        let summary: Vec<String> = (1..=lines)
            .map(|i| format!("summary line {i}<br>"))
            .collect();
        db.insert_item_if_new(&Item {
            id: 0,
            guid: "long".to_string(),
            source_name: "A".to_string(),
            title: "Long item".to_string(),
            url: None,
            summary: Some(summary.join("\n")),
            published_at: None,
            fetched_at: chrono::Utc::now(),
            read: false,
            kind: SourceKind::Rss,
        })
        .unwrap();
        db
    }

    fn detail_focused(db: &Db) -> App {
        let mut app = loaded_app(db);
        press(&mut app, db, KeyCode::Tab); // Items → Detail
        assert_eq!(app.focus, Focus::Detail);
        app
    }

    fn screen(app: &mut App) -> String {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| ui::draw(f, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    // Regression: the selected summary went through html2text on every frame (at
    // least five a second, idle), milliseconds each for a 40 KB issue with tables.
    #[test]
    fn summary_text_is_converted_once_per_summary_and_width() {
        let db = db_with_long_summary(3);
        let mut app = loaded_app(&db);
        screen(&mut app);
        if let Some(cached) = app.rendered_summary.borrow_mut().as_mut() {
            cached.text = "REUSED-TEXT".to_string();
        }
        assert!(screen(&mut app).contains("REUSED-TEXT"), "converted again");

        // A summary the daemon refreshed under the same id is converted anew.
        app.items[0].summary = Some("<p>fresh text</p>".to_string());
        assert!(screen(&mut app).contains("fresh text"));
    }

    // Regression: j in the Detail panel raised detail_scroll with no upper
    // bound, so scrolling past the content left the panel blank.
    #[test]
    fn detail_scroll_stops_at_the_last_line() {
        let db = db_with_long_summary(40);
        let mut app = detail_focused(&db);
        for _ in 0..100 {
            press(&mut app, &db, KeyCode::Char('j'));
        }
        assert!(
            render_at(&mut app, 80, 24).contains("summary line 40"),
            "the last line stays on screen however far j is pressed"
        );
    }

    // Regression: after overscrolling, k first had to unwind every extra j
    // before the view moved.
    #[test]
    fn detail_k_moves_at_once_after_overscrolling() {
        let db = db_with_long_summary(40);
        let mut app = detail_focused(&db);
        for _ in 0..100 {
            press(&mut app, &db, KeyCode::Char('j'));
        }
        render_at(&mut app, 80, 24);
        press(&mut app, &db, KeyCode::Char('k'));
        let screen = render_at(&mut app, 80, 24);
        assert!(
            screen.contains("summary line 39"),
            "one k from the bottom still shows content"
        );
        assert!(
            !screen.contains("summary line 40"),
            "one k from the bottom hides the last line"
        );
    }

    // Regression: a summary shorter than the panel could still be scrolled
    // out of view entirely.
    #[test]
    fn detail_short_content_does_not_scroll() {
        let db = db_with_long_summary(3);
        let mut app = detail_focused(&db);
        for _ in 0..20 {
            press(&mut app, &db, KeyCode::Char('j'));
        }
        let screen = render_at(&mut app, 80, 24);
        assert!(screen.contains("Source: A (RSS)"), "header still shown");
        assert!(screen.contains("summary line 3"), "content still shown");
    }

    // Regression: the bound must count wrapped lines — a single long paragraph
    // wraps into many screen lines, and its end must stay reachable.
    #[test]
    fn detail_scroll_counts_wrapped_lines() {
        let db = Db::open_in_memory().unwrap();
        let words: Vec<String> = (1..=300).map(|i| format!("w{i}")).collect();
        db.insert_item_if_new(&Item {
            id: 0,
            guid: "wrapped".to_string(),
            source_name: "A".to_string(),
            title: "Wrapped item".to_string(),
            url: None,
            summary: Some(words.join(" ")),
            published_at: None,
            fetched_at: chrono::Utc::now(),
            read: false,
            kind: SourceKind::Rss,
        })
        .unwrap();
        let mut app = detail_focused(&db);
        for _ in 0..200 {
            press(&mut app, &db, KeyCode::Char('j'));
        }
        assert!(
            render_at(&mut app, 80, 24).contains("w300"),
            "the end of a wrapped paragraph stays on screen"
        );
    }

    // ── Sidebar cursor across reloads ────────────────────────────────────────

    fn add_item(db: &Db, source: &str, kind: SourceKind) {
        db.insert_item_if_new(&Item {
            id: 0,
            guid: format!(
                "{source}-{}",
                chrono::Utc::now().timestamp_nanos_opt().unwrap()
            ),
            source_name: source.to_string(),
            title: format!("item from {source}"),
            url: None,
            summary: None,
            published_at: None,
            fetched_at: chrono::Utc::now(),
            read: false,
            kind,
        })
        .unwrap();
    }

    fn selected_entry(app: &App) -> String {
        let idx = app
            .sources_state
            .selected()
            .expect("a sidebar entry is selected");
        match &app.sidebar_entries[idx] {
            SidebarEntry::All => "All".to_string(),
            SidebarEntry::Header(h) => format!("header {h}"),
            SidebarEntry::Source(n) | SidebarEntry::Builtin(n) => n.clone(),
        }
    }

    /// Focus the sidebar and move the cursor down to `name`.
    fn select_source(app: &mut App, db: &Db, name: &str) {
        press(app, db, KeyCode::Tab); // Items → Detail
        press(app, db, KeyCode::Tab); // Detail → Sources
        assert_eq!(app.focus, Focus::Sources);
        for _ in 0..app.sidebar_entries.len() {
            if selected_entry(app) == name {
                return;
            }
            press(app, db, KeyCode::Char('j'));
        }
        assert_eq!(selected_entry(app), name);
    }

    // Regression: the sidebar cursor kept its index across reloads while the
    // list is rebuilt in alphabetical order, so a source appearing before the
    // selected one moved the cursor onto its neighbour.
    #[test]
    fn sidebar_cursor_follows_its_source_when_one_is_added_before_it() {
        let db = Db::open_in_memory().unwrap();
        add_item(&db, "Bravo", SourceKind::Rss);
        add_item(&db, "Delta", SourceKind::Rss);
        let mut app = loaded_app(&db);
        select_source(&mut app, &db, "Delta");

        add_item(&db, "Charlie", SourceKind::Rss);
        reload_items(&db, &mut app);

        assert_eq!(selected_entry(&app), "Delta");
    }

    // Regression: the first RSS feed also adds the "─ Feeds" header, shifting
    // every built-in source down two rows under a kept index.
    #[test]
    fn sidebar_cursor_follows_its_source_when_the_feeds_section_appears() {
        let db = Db::open_in_memory().unwrap();
        add_item(&db, "Homebrew", SourceKind::Brew);
        let mut app = loaded_app(&db);
        select_source(&mut app, &db, "Homebrew");

        add_item(&db, "Alpha", SourceKind::Rss);
        reload_items(&db, &mut app);

        assert_eq!(selected_entry(&app), "Homebrew");
    }

    // ── Opening item URLs ────────────────────────────────────────────────────

    /// An in-memory DB holding one item per URL, in the same order.
    fn db_with_urls(urls: &[&str]) -> Db {
        let db = Db::open_in_memory().unwrap();
        for (i, url) in urls.iter().enumerate() {
            db.insert_item_if_new(&Item {
                id: 0,
                guid: format!("url-{i}"),
                source_name: "A".to_string(),
                title: format!("item {i}"),
                url: Some(url.to_string()),
                summary: None,
                published_at: Some(chrono::Utc::now() - chrono::Duration::minutes(i as i64)),
                fetched_at: chrono::Utc::now(),
                read: false,
                kind: SourceKind::Rss,
            })
            .unwrap();
        }
        db
    }

    fn launched() -> Vec<String> {
        LAUNCHED.with(|l| l.borrow().clone())
    }

    /// Press `o` on each item of the list in turn, top to bottom.
    fn open_each_item(app: &mut App, db: &Db) {
        press(app, db, KeyCode::Char('g'));
        for _ in 0..app.filtered_items().len() {
            press(app, db, KeyCode::Char('o'));
            press(app, db, KeyCode::Char('j'));
        }
    }

    // Regression: item URLs come from third-party feeds and were handed to the
    // system opener whatever their scheme, so a feed could open a local file,
    // a network share or an application handler instead of a web page.
    #[test]
    fn item_urls_open_only_over_http_and_https() {
        let urls = [
            "file:///etc/passwd",
            "smb://attacker.example/share",
            "ms-msdt:/id PCWDiagnostic",
            "javascript:alert(1)",
            "-a Calculator",
        ];
        let db = db_with_urls(&urls);
        let mut app = loaded_app(&db);
        open_each_item(&mut app, &db);
        assert_eq!(
            launched(),
            Vec::<String>::new(),
            "no non-web URL may be opened"
        );
    }

    // Web URLs keep opening, from o and from Enter alike, passed on unchanged.
    #[test]
    fn item_web_urls_are_still_opened() {
        let db = db_with_urls(&["https://example.com/a?b=c&d", "HTTP://example.com/upper"]);
        let mut app = loaded_app(&db);
        open_each_item(&mut app, &db);
        press(&mut app, &db, KeyCode::Char('g'));
        press(&mut app, &db, KeyCode::Enter);
        assert_eq!(
            launched(),
            [
                "https://example.com/a?b=c&d",
                "HTTP://example.com/upper",
                "https://example.com/a?b=c&d"
            ]
        );
    }

    // Regression: a refused URL did nothing, with no explanation.
    #[test]
    fn refused_item_url_is_explained_in_the_status_bar() {
        let db = db_with_urls(&["file:///etc/passwd"]);
        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('o'));
        let status = status_row(&mut app, 120, 40);
        assert!(
            status.contains("Not opened: only http and https links are"),
            "{status:?}"
        );
        assert!(
            !status.contains("/etc/passwd"),
            "the URL itself is not echoed"
        );
    }

    // Regression: the launcher's result was discarded (let _ = spawn()), so a
    // missing opener did nothing, with no explanation.
    #[test]
    fn failed_launch_is_explained_in_the_status_bar() {
        LAUNCH_ERROR.with(|e| e.set(Some(io::ErrorKind::NotFound)));
        let db = db_with_urls(&["https://example.com/"]);
        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('o'));
        let status = status_row(&mut app, 120, 40);
        assert!(
            status.contains("Could not open link: simulated launcher failure"),
            "{status:?}"
        );
    }

    // The explanation goes away at the next key press, bringing the hints back.
    #[test]
    fn status_message_clears_on_next_key() {
        let db = db_with_urls(&["file:///etc/passwd"]);
        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('o'));
        press(&mut app, &db, KeyCode::Char('j'));
        let status = status_row(&mut app, 120, 40);
        assert!(!status.contains("Not opened"), "{status:?}");
        assert!(status.contains("[?] Help"), "{status:?}");
    }

    // ── terminal safety ──────────────────────────────────────────────────────

    fn press_with(app: &mut App, db: &Db, code: KeyCode, modifiers: KeyModifiers) -> bool {
        handle_input(Event::Key(KeyEvent::new(code, modifiers)), app, db)
    }

    // Regression: text inputs ignored modifiers, so Ctrl+U (clear line, by habit)
    // or Alt+B typed `u` or `b` into the filter.
    #[test]
    fn ctrl_and_alt_letters_are_not_typed_into_the_filter() {
        let db = db_with_titles(&["one"]);
        let mut app = App::new(true, ThemeMode::Dark);
        reload_items(&db, &mut app);
        press(&mut app, &db, KeyCode::Char('/'));
        press_with(&mut app, &db, KeyCode::Char('u'), KeyModifiers::CONTROL);
        press_with(&mut app, &db, KeyCode::Char('b'), KeyModifiers::ALT);
        press_with(&mut app, &db, KeyCode::Char('A'), KeyModifiers::SHIFT);
        assert_eq!(app.filter_text, "A", "only the shifted letter is text");
    }

    // Regression: the Add Feed modal typed Ctrl+W as `w` into the URL.
    #[test]
    fn ctrl_letters_are_not_typed_into_the_add_feed_modal() {
        let db = db_with_titles(&[]);
        let mut app = App::new(true, ThemeMode::Dark);
        press(&mut app, &db, KeyCode::Char('+'));
        type_text(&mut app, &db, "https://a");
        press_with(&mut app, &db, KeyCode::Char('w'), KeyModifiers::CONTROL);
        assert_eq!(app.add_feed.url, "https://a");
    }

    // Regression: Windows reports AltGr as Ctrl+Alt, so dropping every Ctrl or Alt
    // key lost `@ # ~ { } [ ] \ |` on AZERTY and other AltGr layouts.
    #[test]
    fn altgr_characters_are_typed_into_the_add_feed_modal() {
        let db = db_with_titles(&[]);
        let mut app = App::new(true, ThemeMode::Dark);
        press(&mut app, &db, KeyCode::Char('+'));
        type_text(&mut app, &db, "https://a/");
        let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        press_with(&mut app, &db, KeyCode::Char('~'), altgr);
        press_with(&mut app, &db, KeyCode::Char('u'), KeyModifiers::CONTROL);
        assert_eq!(app.add_feed.url, "https://a/~");
    }

    // Regression: a failed write was printed with eprintln on the alternate screen,
    // where nobody sees it, and the item was shown as read anyway until the next poll.
    #[test]
    fn a_failed_mark_read_leaves_the_item_unread_and_says_why() {
        let db = db_with_titles(&["one"]);
        let mut app = App::new(true, ThemeMode::Dark);
        reload_items(&db, &mut app);
        app.focus = Focus::Items;
        db.refuse_writes().unwrap();
        press(&mut app, &db, KeyCode::Char('r'));
        assert!(
            !app.items[0].read,
            "shown as read although the DB refused the write"
        );
        let message = app.status_message.clone().unwrap_or_default();
        assert!(
            message.contains("not saved"),
            "the status bar must say the change was not saved, got {message:?}"
        );
    }

    // ── sidebar counts and highlights ────────────────────────────────────────

    // Regression: counts were taken from the loaded items, which hold only unread ones
    // when read items are hidden (the default): every source showed unread/unread.
    #[test]
    fn sidebar_counts_show_unread_over_total_when_read_items_are_hidden() {
        let db = db_with_titles(&["one", "two"]);
        let mut app = App::new(true, ThemeMode::Dark);
        reload_items(&db, &mut app);
        db.mark_read(app.items[0].id, true).unwrap();
        let mut app = App::new(false, ThemeMode::Dark);
        reload_items(&db, &mut app);
        let screen = render(&mut app);
        assert!(screen.contains("All (1/2)"), "All count:\n{screen}");
        assert!(screen.contains("A (1/2)"), "source count:\n{screen}");
    }

    // Regression: `u` reloads read items too, which raised every source's item count,
    // and a raised count was taken for new items: every source with read items flashed.
    #[test]
    fn toggling_read_items_does_not_flash_sources() {
        let db = db_with_titles(&["one", "two"]);
        let mut app = App::new(true, ThemeMode::Dark);
        reload_items(&db, &mut app);
        db.mark_read(app.items[0].id, true).unwrap();
        let mut app = App::new(false, ThemeMode::Dark);
        reload_items(&db, &mut app);
        press(&mut app, &db, KeyCode::Char('u'));
        assert!(
            app.highlight_sources.is_empty(),
            "{:?}",
            app.highlight_sources
        );
    }

    // Regression: the newest id seen came from the loaded items only, so with read
    // items hidden, read items newer than every unread one flashed when `u` showed them.
    #[test]
    fn showing_read_items_does_not_flash_them_when_all_are_read() {
        let db = db_with_titles(&["one", "two"]);
        let mut app = App::new(true, ThemeMode::Dark);
        reload_items(&db, &mut app);
        for item in &app.items {
            db.mark_read(item.id, true).unwrap();
        }
        let mut app = App::new(false, ThemeMode::Dark);
        reload_items(&db, &mut app);
        press(&mut app, &db, KeyCode::Char('u'));
        assert!(
            app.highlight_sources.is_empty(),
            "{:?}",
            app.highlight_sources
        );
    }

    // Regression: since the counts come from the DB, `r` left the sidebar's unread
    // count unchanged until the next poll, up to 5 s later.
    #[test]
    fn marking_an_item_read_updates_its_source_count_at_once() {
        let db = db_with_titles(&["one", "two"]);
        let mut app = loaded_app(&db);
        let source = app.selected_item().unwrap().source_name.clone();
        let before = app.source_counts[&source];
        press(&mut app, &db, KeyCode::Char('r'));
        assert_eq!(app.source_counts[&source], (before.0 - 1, before.1));
        press(&mut app, &db, KeyCode::Char('r'));
        assert_eq!(app.source_counts[&source], before);
    }

    // Regression: an empty item list was taken for the first load, so items arriving
    // while nothing was unread were never highlighted.
    #[test]
    fn items_arriving_after_an_empty_list_are_highlighted() {
        let db = db_with_titles(&[]);
        let mut app = App::new(false, ThemeMode::Dark);
        reload_items(&db, &mut app);
        add_item(&db, "B", SourceKind::Rss);
        reload_items(&db, &mut app);
        assert!(
            app.highlight_sources.contains_key("B"),
            "{:?}",
            app.highlight_sources
        );
    }

    // Regression: one item marked read and one new item in the same poll window left the
    // source's count unchanged, so the new item was not highlighted.
    #[test]
    fn a_new_item_is_highlighted_even_when_another_was_read_meanwhile() {
        let db = db_with_titles(&["one"]);
        let mut app = App::new(false, ThemeMode::Dark);
        reload_items(&db, &mut app);
        db.mark_read(app.items[0].id, true).unwrap();
        add_item(&db, "A", SourceKind::Rss);
        reload_items(&db, &mut app);
        assert!(
            app.highlight_sources.contains_key("A"),
            "{:?}",
            app.highlight_sources
        );
    }

    // ── feeds removed from config.toml (F14, option A) ───────────────────────

    fn app_with_config(feeds: &[&str]) -> App {
        let mut app = App::new(true, ThemeMode::Dark);
        app.configured_feeds = Some(feeds.iter().map(|f| f.to_string()).collect());
        app
    }

    // Regression: sources came from the DB only, so a feed removed from config.toml
    // stayed in the sidebar, in All and in the counts for good.
    #[test]
    fn a_feed_removed_from_the_config_is_not_shown() {
        let db = db_with_titles(&["kept"]); // source "A"
        add_item(&db, "Gone", SourceKind::Rss);
        let mut app = app_with_config(&["A"]);
        reload_items(&db, &mut app);
        let screen = render(&mut app);
        assert!(
            !screen.contains("Gone"),
            "removed feed still listed:\n{screen}"
        );
        assert!(
            screen.contains("All (1/1)"),
            "removed feed still counted:\n{screen}"
        );
        assert!(app.items.iter().all(|i| i.source_name == "A"));
    }

    #[test]
    fn built_in_sources_are_shown_whatever_the_config() {
        let db = db_with_titles(&[]);
        add_item(&db, "Homebrew", SourceKind::Brew);
        let mut app = app_with_config(&[]);
        reload_items(&db, &mut app);
        assert!(render(&mut app).contains("Homebrew"));
    }

    #[test]
    fn a_feed_added_back_to_the_config_shows_its_items_again() {
        let db = db_with_titles(&["kept"]);
        let mut app = app_with_config(&[]);
        reload_items(&db, &mut app);
        assert!(app.items.is_empty());
        app.configured_feeds = Some(["A".to_string()].into_iter().collect());
        reload_items(&db, &mut app);
        assert_eq!(app.items.len(), 1, "the items stay in the DB and come back");
        assert!(
            app.highlight_sources.is_empty(),
            "items already in the DB are not new"
        );
    }

    #[test]
    fn the_filter_on_a_feed_removed_from_the_config_is_cleared() {
        let db = db_with_titles(&["kept"]);
        add_item(&db, "Gone", SourceKind::Rss);
        let mut app = app_with_config(&["A", "Gone"]);
        reload_items(&db, &mut app);
        app.source_filter = Some("Gone".to_string());
        app.configured_feeds = Some(["A".to_string()].into_iter().collect());
        reload_items(&db, &mut app);
        assert_eq!(
            app.source_filter, None,
            "an empty list filtered on a hidden source"
        );
    }

    #[test]
    fn configured_feed_names_include_disabled_feeds() {
        // A disabled feed is paused, not removed: its history stays visible.
        let config: Config = toml::from_str(
            "[[feeds]]\nname = \"On\"\nurl = \"u1\"\n\n[[feeds]]\nname = \"Off\"\nurl = \"u2\"\nenabled = false\n",
        )
        .unwrap();
        let names = configured_feed_names(&config);
        assert!(names.contains("On") && names.contains("Off"));
    }

    // ── feed text reaching the terminal ──────────────────────────────────────

    // Titles and links are stored as the feed sent them; what keeps an escape
    // sequence (ESC, BEL, the 8-bit CSI) in a title off the terminal is ratatui,
    // which drops graphemes holding a control character when it builds spans and
    // writes the buffer. This guards that assumption across ratatui upgrades.
    #[test]
    fn feed_titles_and_links_carry_no_control_characters_to_the_screen() {
        let db = Db::open_in_memory().unwrap();
        db.insert_item_if_new(&Item {
            id: 0,
            guid: "evil".to_string(),
            source_name: "A".to_string(),
            title: "Evil \u{1b}]52;c;Zm9v\u{7} title \u{9b}31m".to_string(),
            url: Some("https://example.com/\u{1b}[2J".to_string()),
            summary: None,
            published_at: None,
            fetched_at: chrono::Utc::now(),
            read: false,
            kind: SourceKind::Rss,
        })
        .unwrap();
        let mut app = loaded_app(&db);
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
        let cells: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        let bad: Vec<char> = cells.chars().filter(|c| c.is_control()).collect();
        assert!(bad.is_empty(), "control characters on screen: {bad:?}");
        assert!(cells.contains("Evil"), "the title is still shown");
    }

    // Regression: while an editor saved config.toml (file renamed away, or truncated
    // before being written), the reread found no feed, so every feed vanished from
    // the TUI for a poll and a filter on one of them was reset to All.
    #[test]
    fn config_being_saved_keeps_the_last_feed_list() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert_eq!(reread_feed_names(&path), None, "missing file");
        std::fs::write(&path, "").unwrap();
        assert_eq!(reread_feed_names(&path), None, "empty file");
        std::fs::write(&path, "[[feeds]]\nname = \"A\"\nurl = ").unwrap();
        assert_eq!(reread_feed_names(&path), None, "half-written file");
        std::fs::write(&path, "[[feeds]]\nname = \"A\"\nurl = \"u\"\n").unwrap();
        assert_eq!(reread_feed_names(&path), Some(["A".to_string()].into()));
        // A saved file with no feed left is a real removal, not a save in progress.
        std::fs::write(&path, "[app]\ntheme = \"default\"\n").unwrap();
        assert_eq!(reread_feed_names(&path), Some(Default::default()));
    }

    // Regression: the screen kept the terminal's background and default text color,
    // so a theme meant for a light background was drawn on a dark one, and the
    // reverse. Every cell, popups included, now carries the theme's colors.
    #[test]
    fn every_theme_paints_every_cell_including_popups() {
        use ratatui::style::Color;
        let db = db_with_titles(&["one", "two"]);
        for theme in [
            ThemeMode::Dark,
            ThemeMode::Light,
            ThemeMode::Nineties,
            ThemeMode::Neon,
        ] {
            for popup in ["none", "help", "add feed"] {
                let mut app = App::new(true, theme);
                reload_items(&db, &mut app);
                match popup {
                    "help" => app.show_help = true,
                    "add feed" => {
                        press(&mut app, &db, KeyCode::Char('+'));
                    }
                    _ => {}
                }
                let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
                terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
                let inherited = terminal
                    .backend()
                    .buffer()
                    .content()
                    .iter()
                    .filter(|c| c.bg == Color::Reset || c.fg == Color::Reset)
                    .count();
                assert_eq!(
                    inherited, 0,
                    "{theme:?}, {popup}: cells with the terminal's colors"
                );
            }
        }
    }

    // Regression: an unfocused panel's title took the border's color, a pale gray
    // on the light themes that was barely readable.
    #[test]
    fn unfocused_panel_titles_use_the_text_color() {
        let db = db_with_titles(&["one"]);
        for theme in [ThemeMode::Light, ThemeMode::Neon] {
            let mut app = App::new(true, theme);
            reload_items(&db, &mut app);
            let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
            terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
            let buffer = terminal.backend().buffer();
            let row: Vec<String> = (0..100)
                .map(|x| buffer[(x, 0)].symbol().to_string())
                .collect();
            let x = row.windows(6).position(|w| w.concat() == "Detail").unwrap() as u16;
            assert_eq!(buffer[(x, 0)].fg, app.palette.fg, "{theme:?}");
        }
    }

    // Regression: a typo in `theme =` silently fell back to dark.
    #[test]
    fn an_unknown_theme_name_falls_back_to_dark_and_says_so() {
        assert_eq!(configured_theme("neon"), (ThemeMode::Neon, None));
        let (theme, warning) = configured_theme("noen");
        assert_eq!(theme, ThemeMode::Dark);
        let warning = warning.expect("a typo must be reported");
        assert!(
            warning.contains("noen") && warning.contains("neon"),
            "{warning}"
        );
    }
}
