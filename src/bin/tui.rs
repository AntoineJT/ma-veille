use anyhow::Result;
use crossterm::{
    event::{KeyCode, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ma_veille::{
    app::{
        AddFeedField, AddFeedState, App, Focus, HIGHLIGHT_DURATION_MS, Palette, SidebarEntry,
        ThemeMode,
    },
    config::{self, Config, FeedConfig},
    db::Db,
    events::{AppEvent, spawn_input_task},
    rss, ui,
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::io;
use std::process::Command;
use std::time::Duration;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<()> {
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

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let theme = ThemeMode::from(config.app.theme.as_str());
    let mut app = App::new(config.app.show_read, theme);

    // Initial load
    reload_items(&db, &mut app);

    let result = run_loop(&mut terminal, &mut app, &mut rx, &db, &tx).await;

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

async fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    rx: &mut mpsc::Receiver<AppEvent>,
    db: &Db,
    tx: &mpsc::Sender<AppEvent>,
) -> Result<()> {
    loop {
        terminal.draw(|f| ui::draw(f, app))?;

        let Some(event) = rx.recv().await else { break };

        match event {
            AppEvent::DbPoll => reload_items(db, app),
            AppEvent::FeedFetched(ok) => {
                reload_items(db, app);
                if ok {
                    app.add_feed = AddFeedState::default();
                } else {
                    app.add_feed.status = None;
                    app.add_feed.error = Some("Could not fetch feed".to_string());
                }
            }
            AppEvent::Tick => {}
            AppEvent::Terminal(ev) => {
                if handle_input(ev, app, db, tx) {
                    break;
                }
            }
        }
    }
    Ok(())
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

fn reload_items(db: &Db, app: &mut App) {
    // Snapshot counts before reload; empty map = first load → apply_highlights is a no-op.
    let old_counts: std::collections::HashMap<String, usize> =
        app.items
            .iter()
            .fold(std::collections::HashMap::new(), |mut m, i| {
                *m.entry(i.source_name.clone()).or_insert(0) += 1;
                m
            });

    // Always load all items — source filtering is applied in-memory by filtered_items()
    match db.load_items(app.show_read, None) {
        Ok(items) => app.items = items,
        Err(e) => eprintln!("[tui] DB load error: {}", e),
    }

    // Highlight sources that gained new items (skipped on first load via apply_highlights)
    app.apply_highlights(&old_counts);
    // Expire old highlight entries
    app.highlight_sources
        .retain(|_, t| t.elapsed().as_millis() < HIGHLIGHT_DURATION_MS);
    match db.source_names_by_kind() {
        Ok((rss, builtins)) => {
            app.sidebar_entries = build_sidebar_entries(&rss, &builtins);
            app.rss_sources = rss;
            app.builtins = builtins;
        }
        Err(e) => eprintln!("[tui] DB source names error: {}", e),
    }
    // Keep selection in bounds after reload
    let len = app.filtered_items().len();
    if len == 0 {
        app.items_state.select(None);
    } else if app.items_state.selected().is_none_or(|i| i >= len) {
        app.items_state.select(Some(len.saturating_sub(1)));
    }
}

fn handle_input(
    ev: crossterm::event::Event,
    app: &mut App,
    db: &Db,
    tx: &tokio::sync::mpsc::Sender<AppEvent>,
) -> bool {
    use crossterm::event::Event;

    let Event::Key(key) = ev else { return false };

    // Help overlay: only ? and Esc are active
    if app.show_help {
        match key.code {
            KeyCode::Char('?') | KeyCode::Esc => app.show_help = false,
            _ => {}
        }
        return false;
    }

    // Add-feed modal
    if app.add_feed.active {
        handle_add_feed_input(key.code, app, tx);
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
            KeyCode::Char(c) => {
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
    if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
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
                if let Err(e) = db.mark_read(id, new_read) {
                    eprintln!("[tui] mark_read error: {}", e);
                }
                if let Some(i) = app.items.iter_mut().find(|x| x.id == id) {
                    i.read = new_read;
                }
            }
        }
        KeyCode::Char('u') => {
            app.show_read = !app.show_read;
            reload_items(db, app);
        }
        KeyCode::Char('T') => {
            app.theme = app.theme.toggle();
            app.palette = Palette::from(app.theme);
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
        KeyCode::Char('o') => {
            if let Some(item) = app.selected_item()
                && let Some(url) = item.url.clone()
            {
                let _ = Command::new("open").arg(&url).spawn();
            }
        }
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
            Focus::Items => {
                if let Some(item) = app.selected_item()
                    && let Some(url) = item.url.clone()
                {
                    let _ = Command::new("open").arg(&url).spawn();
                }
            }
            Focus::Detail => {}
        },
        KeyCode::Char('+') => {
            app.add_feed = AddFeedState::open();
        }
        _ => {}
    }

    false
}

fn handle_add_feed_input(code: KeyCode, app: &mut App, tx: &tokio::sync::mpsc::Sender<AppEvent>) {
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
        KeyCode::Char(c) => {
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
                    // Fetch the new feed immediately in a background task
                    let feed = FeedConfig {
                        name: name.clone(),
                        url: url.clone(),
                        enabled: true,
                    };
                    let tx2 = tx.clone();
                    tokio::spawn(async move {
                        let ok = async {
                            let client = reqwest::Client::builder()
                                .user_agent("ma-veille/0.1")
                                .build()
                                .ok()?;
                            let items = rss::poll_once(&feed, &client).await.ok()?;
                            let db = Db::open().ok()?;
                            for item in &items {
                                let _ = db.insert_item_if_new(item);
                            }
                            Some(())
                        }
                        .await
                        .is_some();
                        let _ = tx2.send(AppEvent::FeedFetched(ok)).await;
                    });
                    // Show confirmation — user dismisses with Enter or Esc
                    app.add_feed.status = Some(format!("\"{}\" added — fetching…", name));
                }
            }
        }
        _ => {}
    }
}
