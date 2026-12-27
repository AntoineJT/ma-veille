// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::{configured_terminal_background, configured_theme, reread_feeds};
use chrono::{Local, TimeZone};
use ma_veille_core::config::{Config, FeedConfig};
use ma_veille_core::models::NewItem;
use ma_veille_core::models::SourceKind;
use ma_veille_tui::app::{AddFeedField, SidebarEntry};
use ma_veille_tui::theme::ThemeMode;
use ma_veille_tui::ui::{self, View};
use ratatui::{Terminal, backend::TestBackend, style::Color};
use std::time::Duration;

// The tests replace `launch`, the only code that uses it: cargo would report it as unused.
use open as _;

/// For the tests that never write the config.
const NO_CONFIG: &str = "/nonexistent/config.toml";

fn press(app: &mut App, db: &Db, code: KeyCode) -> bool {
    press_with(app, db, code, KeyModifiers::NONE)
}

fn ctrl_c(app: &mut App, db: &Db) -> bool {
    handle(
        Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        app,
        db,
        Path::new(NO_CONFIG),
    )
}

// On Windows, a terminal reports a key when it is released too: `b` turned the
// background on, then off again.
#[test]
fn a_key_acts_once_when_its_release_is_reported_too() {
    use crossterm::event::KeyEventKind;
    let db = db_with_titles(&[]);
    let mut app = loaded_app(&db);
    for kind in [KeyEventKind::Press, KeyEventKind::Release] {
        let key = KeyEvent::new_with_kind(KeyCode::Char('?'), KeyModifiers::NONE, kind);
        handle(Event::Key(key), &mut app, &db, Path::new(NO_CONFIG));
    }
    assert!(
        app.show_help,
        "closed by the release of the key that opened it"
    );
}

fn type_text(app: &mut App, db: &Db, text: &str) {
    for c in text.chars() {
        press(app, db, KeyCode::Char(c));
    }
}

/// An unread RSS item of source "A", fetched now: tests override the fields that
/// matter to them (`NewItem { title: …, ..test_item() }`).
fn test_item() -> NewItem {
    NewItem {
        guid: "guid".to_string(),
        known_by_link: false,
        source_name: "A".to_string(),
        title: Some("item".to_string()),
        url: None,
        summary: None,
        published_at: None,
        fetched_at: chrono::Utc::now(),
        kind: SourceKind::Rss,
    }
}

/// Stores `item`, as the daemon would.
#[expect(
    clippy::disallowed_methods,
    reason = "the tests need items, which only the daemon writes"
)]
fn store(db: &Db, item: NewItem) {
    db.daemon().insert_item_if_new(&item).unwrap();
}

/// An in-memory DB holding one RSS item per title, all from source "A".
fn db_with_titles(titles: &[&str]) -> Db {
    let db = Db::open_in_memory().unwrap();
    for (i, title) in titles.iter().enumerate() {
        store(
            &db,
            NewItem {
                guid: format!("guid-{}", i),
                source_name: "A".to_string(),
                title: Some(title.to_string()),
                fetched_at: chrono::Utc::now(),
                ..test_item()
            },
        );
    }
    db
}

fn loaded_app(db: &Db) -> App {
    loaded_app_with(db, true)
}

fn loaded_app_with(db: &Db, show_read: bool) -> App {
    let mut app = App::new(show_read, ThemeMode::Dark);
    reload_items(db, &mut app);
    app
}

/// Render one frame, as the main loop does before handling each event.
fn render(app: &mut App) -> String {
    render_at(app, 120, 30)
}

/// One frame of `width` × `height`, as drawn cells.
fn buffer_at(app: &mut App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    draw_with(&mut View::new(true), app, width, height)
}

fn draw_with(view: &mut View, app: &mut App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| ui::draw(f, app, view)).unwrap();
    terminal.backend().buffer().clone()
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

    let mut app = loaded_app(&db);
    press(&mut app, &db, KeyCode::Char('f'));
    assert!(ctrl_c(&mut app, &db), "from the Feeds window");
}

// ── adding a feed ────────────────────────────────────────────────────────

/// An app, its database and its config file, for the keys that write them.
struct Session {
    app: App,
    db: Db,
    dir: tempfile::TempDir,
}

impl Session {
    fn new(config: &str) -> Self {
        let session = Self {
            app: App::new(true, ThemeMode::Dark),
            db: Db::open_in_memory().unwrap(),
            dir: tempfile::tempdir().unwrap(),
        };
        std::fs::write(session.config_path(), config).unwrap();
        session.reloaded()
    }

    /// As at each poll.
    fn reloaded(mut self) -> Self {
        self.app
            .set_feeds(reread_feeds(&self.config_path()).unwrap_or_default());
        reload_items(&self.db, &mut self.app);
        self
    }

    fn config_path(&self) -> std::path::PathBuf {
        self.dir.path().join("config.toml")
    }

    fn config(&self) -> String {
        std::fs::read_to_string(self.config_path()).unwrap()
    }

    fn press(&mut self, code: KeyCode) {
        let path = self.config_path();
        let event = Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        handle(event, &mut self.app, &self.db, &path);
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.press(KeyCode::Char(c));
        }
    }

    /// Types a feed in the Add Feed modal and confirms it.
    fn add(&mut self, url: &str, name: &str) {
        self.press(KeyCode::Char('+'));
        self.type_text(url);
        self.press(KeyCode::Enter);
        for _ in 0..self.app.add_feed.name.chars().count() {
            self.press(KeyCode::Backspace); // the suggestion
        }
        self.type_text(name);
        self.press(KeyCode::Enter);
    }

    fn screen(&mut self) -> String {
        render_at(&mut self.app, 120, 30)
    }
}

const LWN: &str = "[[feeds]]\nname = \"LWN\"\nurl = \"https://lwn.net/headlines/rss\"\n";

#[test]
fn an_added_feed_is_saved_and_the_modal_closes() {
    let mut s = Session::new("");
    s.add("https://lwn.net/headlines/rss", "LWN");
    assert!(!s.app.add_feed.active);
    assert!(s.screen().contains("LWN added"));
    let config: Config = s.config().parse().unwrap();
    assert_eq!(config.feeds.len(), 1);
    assert_eq!(config.feeds[0].name, "LWN");
    assert_eq!(config.feeds[0].url, "https://lwn.net/headlines/rss");

    // Regression: Enter again saved the same feed twice.
    s.app.focus = Focus::Detail; // where Enter does nothing
    s.press(KeyCode::Enter);
    assert_eq!(s.config().matches("[[feeds]]").count(), 1);
}

// Regression: without a name, the whole address became one, private token included.
#[test]
fn a_feed_added_without_a_name_takes_its_domain() {
    let mut s = Session::new("");
    s.add("https://git.example/a.atom?feed_token=secret", "");
    let config: Config = s.config().parse().unwrap();
    assert_eq!(config.feeds[0].name, "git.example");
}

// The modal closes at once: a second Enter must not reach the list behind it.
#[test]
fn enter_pressed_twice_to_add_a_feed_opens_no_article() {
    let mut s = Session::new("[[feeds]]\nname = \"A\"\nurl = \"https://a.com/rss\"\n");
    let item = NewItem {
        source_name: "A".to_string(),
        url: Some("https://example.com/article".to_string()),
        ..test_item()
    };
    store(&s.db, item);
    s = s.reloaded();
    s.app.focus = Focus::Items;
    assert!(s.app.selected_item().is_some());
    s.add("https://lwn.net/headlines/rss", "LWN");
    s.press(KeyCode::Enter);
    assert!(LAUNCHED.with(|l| l.borrow().is_empty()));
}

// Regression: any text was saved as an address, and only the daemon's log said that it
// could not be fetched.
#[test]
fn an_address_that_is_not_a_web_one_is_refused_at_once() {
    for url in [
        "",
        "lwn.net/rss",
        "ftp://lwn.net",
        "https://",
        "https://exa mple.com/rss",
        "https://lwn.net:99999/rss",
        "é",
    ] {
        let mut s = Session::new("");
        s.press(KeyCode::Char('+'));
        s.type_text(url);
        s.press(KeyCode::Enter);
        assert!(s.screen().contains("⚠"), "{url:?} accepted");
        assert_eq!(s.app.add_feed.field, AddFeedField::Url, "{url:?}");
        assert_eq!(s.app.add_feed.url, url, "to correct, not to type again");
        assert_eq!(s.config(), "");
    }
}

#[test]
fn an_address_corrected_from_the_name_field_is_checked_again() {
    let mut s = Session::new("");
    s.press(KeyCode::Char('+'));
    s.type_text("lwn.net/rss");
    s.press(KeyCode::Tab);
    s.press(KeyCode::Enter);
    assert_eq!(s.app.add_feed.field, AddFeedField::Url);
    assert_eq!(s.config(), "");
}

// Regression: a second feed of the same name was saved, and the two were mixed up.
#[test]
fn a_name_already_taken_is_refused() {
    for (name, why) in [
        ("LWN", "You already have a feed with this name"),
        ("Homebrew", "Homebrew is built in: choose another name"),
    ] {
        let mut s = Session::new(LWN);
        s.add("https://example.com/rss", name);
        assert!(s.screen().contains(why), "{}", s.screen());
        assert_eq!(s.config(), LWN);
    }
}

// Regression: with `feeds = []`, the added feed made the file invalid, and neither
// program started again.
#[test]
fn a_config_that_cannot_be_edited_is_said_and_left_as_it_is() {
    let mut s = Session::new("feeds = []\n");
    s.add("https://lwn.net/headlines/rss", "LWN");
    let config: Config = s.config().parse().unwrap();
    assert_eq!(config.feeds.len(), 1);

    let mut s = Session::new("[app\n");
    s.add("https://lwn.net/headlines/rss", "LWN");
    assert!(s.screen().contains("Not saved: config.toml has a mistake"));
    assert_eq!(s.config(), "[app\n");
}

#[test]
fn the_mistake_that_refuses_a_feed_is_shown_whole() {
    for (config, why) in [
        ("[app\n", "unclosed table, expected `]`"),
        (
            "[app]\ntheme = 3\n",
            "invalid type: integer `3`, expected a string",
        ),
    ] {
        let mut s = Session::new(config);
        s.add("https://lwn.net/headlines/rss", "LWN");
        // On several lines, between the borders of the window.
        let screen = s.screen().replace('│', " ");
        let words: Vec<&str> = screen.split_whitespace().collect();
        let said = format!("Not saved: config.toml has a mistake: {why}");
        assert!(words.join(" ").contains(&said), "{}", s.screen());
    }
}

// ── the Feeds window ─────────────────────────────────────────────────────

const THREE_FEEDS: &str = r#"# Mine
[[feeds]]
name = "LWN"
url = "https://lwn.net/headlines/rss"

[[feeds]]
name = "Rust Blog"
url = "https://blog.rust-lang.org/feed.xml"
enabled = false

[[feeds]]
name = "Empty"
url = "https://example.com/rss"
"#;

/// The Feeds window open on Empty, LWN (two items) and Rust Blog (one, paused).
fn feeds_window() -> Session {
    let mut s = Session::new(THREE_FEEDS);
    for (guid, source) in [("1", "LWN"), ("2", "LWN"), ("3", "Rust Blog")] {
        let item = NewItem {
            guid: guid.to_string(),
            source_name: source.to_string(),
            ..test_item()
        };
        store(&s.db, item);
    }
    s = s.reloaded();
    s.press(KeyCode::Char('f'));
    s
}

#[test]
fn the_feeds_window_hides_the_parameters_of_an_address() {
    let mut s = Session::new(
        "[[feeds]]\nname = \"Git\"\nurl = \"https://git.example/a.atom?feed_token=secret\"\n",
    );
    s.press(KeyCode::Char('f'));
    let screen = s.screen();
    assert!(screen.contains("git.example/a.atom?…"), "{screen}");
    assert!(!screen.contains("secret"), "{screen}");
}

fn selected(s: &Session) -> &str {
    &s.app.selected_feed().unwrap().name
}

fn stored(s: &Session) -> usize {
    s.db.load_items(true).unwrap().len()
}

#[test]
fn the_feeds_window_lists_every_feed_even_one_without_items() {
    let screen = feeds_window().screen();
    for text in [
        "Feeds (3)",
        "0/0        example.com/rss",
        "2/2        lwn.net/headlines/rss",
        "1/1        paused  blog.rust-lang.org/feed.xml",
    ] {
        assert!(screen.contains(text), "{text:?} missing:\n{screen}");
    }
}

#[test]
fn the_feeds_window_says_how_to_start_when_there_is_no_feed() {
    let mut s = Session::new("");
    s.press(KeyCode::Char('f'));
    assert!(s.screen().contains("No feeds yet. Press +"));
    for key in ['x', 'p', 'j', 'k'] {
        s.press(KeyCode::Char(key)); // nothing to act on
    }
    s.press(KeyCode::Enter);
    assert!(s.app.feeds_window.is_some());
    s.press(KeyCode::Esc);
    assert!(s.app.feeds_window.is_none());
}

#[test]
fn a_removed_feed_keeps_its_items_unless_asked() {
    let mut s = feeds_window();
    s.press(KeyCode::Down);
    s.press(KeyCode::Char('x'));
    let screen = s.screen();
    assert!(screen.contains("Remove LWN from your feeds?"), "{screen}");
    assert!(screen.contains("[ ] Also delete its 2 items"), "{screen}");
    let explained = screen.contains("Otherwise hidden until you add it again");
    assert!(explained, "cut off by the window: {screen}");
    s.press(KeyCode::Enter);
    assert!(s.screen().contains("LWN removed"));
    assert!(!s.config().contains("LWN") && s.config().contains("Rust Blog"));
    assert_eq!(stored(&s), 3);
    assert_eq!(s.app.items.len(), 1, "hidden at once");

    s.press(KeyCode::Esc);
    s.add("https://lwn.net/headlines/rss", "LWN");
    assert_eq!(s.app.items.len(), 3, "back at once with the feed");
}

#[test]
fn the_items_of_a_removed_feed_are_deleted_when_the_box_is_checked() {
    let mut s = feeds_window();
    s.press(KeyCode::Down);
    s.press(KeyCode::Char('x'));
    s.press(KeyCode::Char(' '));
    assert!(s.screen().contains("[x] Also delete its 2 items"));
    s.press(KeyCode::Enter);
    let left = s.db.load_items(true).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].source_name, "Rust Blog");
}

// Items are stored by name: deleting them would take those of the feed that stays.
#[test]
fn deleting_the_items_is_not_offered_while_another_feed_has_the_name() {
    let twin = "[[feeds]]\nname = \"LWN\"\nurl = \"https://lwn.net/other\"\n";
    let s = feeds_window();
    std::fs::write(s.config_path(), format!("{THREE_FEEDS}\n{twin}")).unwrap();
    let mut s = s.reloaded();
    s.press(KeyCode::Down);
    s.press(KeyCode::Char('x'));
    assert!(!s.screen().contains("Also delete"));
    s.press(KeyCode::Char(' '));
    s.press(KeyCode::Enter);
    assert_eq!(s.config().matches("LWN").count(), 1);
    assert_eq!(stored(&s), 3);
}

// The file can change while the removal waits to be confirmed.
#[test]
fn items_are_kept_when_another_feed_took_the_name_meanwhile() {
    let twin = "[[feeds]]\nname = \"LWN\"\nurl = \"https://lwn.net/other\"\n";
    let mut s = feeds_window();
    s.press(KeyCode::Down);
    s.press(KeyCode::Char('x'));
    s.press(KeyCode::Char(' '));
    std::fs::write(s.config_path(), format!("{THREE_FEEDS}\n{twin}")).unwrap();
    s.press(KeyCode::Enter);
    assert_eq!(s.config().matches("LWN").count(), 1);
    assert_eq!(stored(&s), 3);
    let screen = s.screen();
    assert!(screen.contains("another feed has this name"), "{screen}");
}

#[test]
fn the_status_bar_shows_under_a_long_list_of_feeds() {
    let config: String = (10..60)
        .map(|i| format!("[[feeds]]\nname = \"feed {i}\"\nurl = \"https://example.com/{i}\"\n"))
        .collect();
    let mut s = Session::new(&config);
    s.press(KeyCode::Char('f'));
    s.press(KeyCode::Char('p'));
    let status = status_row(&mut s.app, 80, 24);
    assert!(status.contains("feed 10 paused"), "{status}");
}

// Regression: the window closed on an empty list, without a word.
#[test]
fn enter_on_a_feed_whose_items_are_all_read_says_how_to_see_them() {
    let mut s = feeds_window();
    s.app.show_read = false;
    s.app.filter_text = "none of its titles".to_string();
    for item in s.db.load_items(true).unwrap() {
        s.db.mark_read(item.id, true).unwrap();
    }
    s = s.reloaded();
    s.press(KeyCode::Down);
    s.press(KeyCode::Enter);
    let screen = s.screen();
    assert!(
        screen.contains("LWN: everything is read, [u] shows it"),
        "{screen}"
    );
    s.press(KeyCode::Char('u'));
    assert_eq!(s.app.filtered_items().len(), 2);
}

#[test]
fn a_canceled_removal_changes_nothing() {
    let mut s = feeds_window();
    s.press(KeyCode::Char('x'));
    assert!(!s.screen().contains("Also delete"), "it has no items");
    s.press(KeyCode::Char(' '));
    s.press(KeyCode::Esc);
    assert!(s.app.feeds_window.is_some(), "back to the list");
    assert_eq!(s.config(), THREE_FEEDS);
    assert_eq!(stored(&s), 3);
}

// What the user asked for is done, whoever removed the feed.
#[test]
fn a_feed_already_removed_by_hand_is_removed_without_an_error() {
    let mut s = feeds_window();
    s.press(KeyCode::Down);
    s.press(KeyCode::Char('x'));
    s.press(KeyCode::Char(' '));
    std::fs::write(s.config_path(), "# none left\n").unwrap();
    s.press(KeyCode::Enter);
    let screen = s.screen();
    assert!(screen.contains("LWN removed"), "{screen}");
    assert!(screen.contains("No feeds yet"), "{screen}");
    assert_eq!(s.config(), "# none left\n");
    assert_eq!(stored(&s), 1, "its items go, as asked");
}

#[test]
fn items_stay_when_the_feed_cannot_be_removed_from_the_config() {
    let mut s = feeds_window();
    s.press(KeyCode::Down);
    s.press(KeyCode::Char('x'));
    s.press(KeyCode::Char(' '));
    std::fs::write(s.config_path(), "[app\n").unwrap();
    s.press(KeyCode::Enter);
    assert!(
        s.screen()
            .contains("Not removed: config.toml has a mistake")
    );
    assert_eq!(stored(&s), 3);
}

#[test]
fn items_that_cannot_be_deleted_are_said() {
    let mut s = feeds_window();
    s.press(KeyCode::Down);
    s.press(KeyCode::Char('x'));
    s.press(KeyCode::Char(' '));
    s.db.refuse_writes().unwrap();
    s.press(KeyCode::Enter);
    assert!(s.screen().contains("LWN removed, but not its items"));
}

#[test]
fn p_pauses_a_feed_then_resumes_it() {
    let mut s = feeds_window();
    s.press(KeyCode::Down);
    s.press(KeyCode::Char('p'));
    let screen = s.screen();
    assert!(screen.contains("LWN paused"), "{screen}");
    assert!(screen.contains("paused  lwn.net"), "{screen}");
    let config: Config = s.config().parse().unwrap();
    assert_eq!(config.enabled_feeds().len(), 1);

    s.press(KeyCode::Char('p'));
    assert!(s.screen().contains("LWN resumed"));
    let config: Config = s.config().parse().unwrap();
    assert_eq!(config.enabled_feeds().len(), 2);
}

// Regression: `p` took in the whole new list of feeds, so that the next poll saw no change
// and the items of the feeds edited by hand did not follow.
#[test]
fn p_also_shows_what_an_edit_by_hand_changed() {
    let mut s = feeds_window();
    let text = s.config().replace("Rust Blog", "Renamed by hand");
    std::fs::write(s.config_path(), text).unwrap();
    s.press(KeyCode::Char('p'));
    assert!(s.app.items.iter().all(|item| item.source_name == "LWN"));
}

#[test]
fn enter_shows_the_items_of_the_feed_even_hidden() {
    let mut s = feeds_window();
    s.app.toggle_hidden("LWN");
    s.press(KeyCode::Down);
    s.press(KeyCode::Enter);
    assert!(s.app.feeds_window.is_none());
    assert_eq!(s.app.source_filter.as_deref(), Some("LWN"));
    assert_eq!(s.app.filtered_items().len(), 2);

    let mut s = feeds_window();
    s.press(KeyCode::Enter);
    assert!(s.app.feeds_window.is_some());
    assert!(s.screen().contains("Empty has no items yet"));
}

#[test]
fn a_feed_added_from_the_window_is_selected() {
    let mut s = feeds_window();
    s.add("https://m.example.com/rss", "Mid");
    assert!(s.app.feeds_window.is_some());
    assert_eq!(selected(&s), "Mid");
}

#[test]
fn the_window_follows_its_feed_when_the_config_changes() {
    let mut s = feeds_window();
    s.press(KeyCode::Down);
    let config = format!("{THREE_FEEDS}\n[[feeds]]\nname = \"A\"\nurl = \"https://a.com\"\n");
    std::fs::write(s.config_path(), config).unwrap();
    let mut s = s.reloaded();
    assert_eq!(selected(&s), "LWN");

    // Past the last row, then removed: on the one that is now the last.
    for _ in 0..9 {
        s.press(KeyCode::Down);
    }
    assert_eq!(selected(&s), "Rust Blog");
    s.press(KeyCode::Char('x'));
    s.press(KeyCode::Enter);
    assert_eq!(selected(&s), "LWN");
    s.press(KeyCode::Up);
    assert_eq!(selected(&s), "Empty", "one step up moves at once");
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
    assert!(app.selected_item().is_none());

    press(&mut app, &db, KeyCode::Esc);
    reload_items(&db, &mut app); // next DB poll
    assert_eq!(app.item_row, 0);
}

// Regression: nothing stayed selected until the next poll, up to five seconds later.
#[test]
fn an_item_is_selected_as_soon_as_the_list_has_some_again() {
    let db = db_with_titles(&["one", "two", "three"]);
    let mut app = loaded_app(&db);
    for back in [KeyCode::Backspace, KeyCode::Esc] {
        press(&mut app, &db, KeyCode::Char('/'));
        type_text(&mut app, &db, "x");
        render(&mut app);
        assert!(app.selected_item().is_none());
        press(&mut app, &db, back);
        assert!(app.selected_item().is_some(), "after {back:?}");
        press(&mut app, &db, KeyCode::Esc);
    }

    app.toggle_hidden("A");
    render(&mut app);
    app.toggle_hidden("A");
    assert!(
        app.selected_item().is_some(),
        "after the source is shown again"
    );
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
    text_of(&buffer_at(app, width, height))
}

fn text_of(buffer: &ratatui::buffer::Buffer) -> String {
    buffer.content().iter().map(|cell| cell.symbol()).collect()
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
// way to scroll, so on a short terminal the GPL notice at its end was never shown.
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

/// The character keys that `source` acts on, named as the help and the docs write them:
/// `x`, `Space`, `Ctrl+X`. A pattern may hold several (`Char('a' | 'b')`), or none
/// (`Char(c)`, any text).
fn handled_keys(source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for rest in source.split("KeyCode::Char(").skip(1) {
        let line = rest.lines().next().unwrap_or_default();
        let ctrl = line.contains("KeyModifiers::CONTROL");
        let mut chars = rest.chars();
        while let Some(c) = chars.next().filter(|c| *c != ')') {
            if c != '\'' {
                continue;
            }
            let key = match chars.next() {
                Some('\\') => chars.next(),
                key => key,
            };
            chars.next(); // the closing quote
            keys.extend(key.map(|key| match key {
                ' ' => "Space".to_string(),
                _ if ctrl => format!("Ctrl+{}", key.to_ascii_uppercase()),
                _ => key.to_string(),
            }));
        }
    }
    keys
}

#[test]
fn keys_are_read_out_of_every_form_of_pattern() {
    let source = r"
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {}
        KeyCode::Char('c') | KeyCode::Down => {}
        KeyCode::Char('a' | ')') => {}
        KeyCode::Char('\'') | KeyCode::Char(' ') => {}
        KeyCode::Char(c) if is_text(key.modifiers) => 'z',";
    assert_eq!(
        handled_keys(source),
        ["Ctrl+C", "c", "a", ")", "'", "Space"]
    );
}

// A key is written in three places: the code, the help overlay and the docs.
#[test]
fn every_key_is_in_the_help_overlay_and_the_docs() {
    let db = db_with_titles(&["one"]);
    let mut app = help_open(&db);
    // As wide as the help, so that no panel shows beside it.
    let screen: Vec<char> = render_at(&mut app, 48, 60).chars().collect();
    // Help lines are "  <keys>   <what they do>", the keys on 14 columns.
    let help: Vec<String> = screen
        .chunks(48)
        .map(|row| row.iter().collect::<String>())
        .filter_map(|row| Some(row.split_once("│  ")?.1.chars().take(14).collect()))
        .collect();
    // The first column of the tables: the prose around them names keys too.
    let docs: Vec<&str> = include_str!("../../../docs/keybindings.md")
        .lines()
        .filter_map(|line| line.strip_prefix("| ")?.split(" | ").next())
        .collect();
    let keys = handled_keys(include_str!("input.rs"));
    assert!(keys.iter().any(|key| key == "T"), "{keys:?}");
    for key in keys {
        assert!(
            help.iter()
                .any(|keys| keys.split(" / ").any(|k| k.trim() == key)),
            "{key} is missing from the help overlay (draw_help in ui.rs)"
        );
        assert!(
            docs.iter().any(|cell| cell.contains(&format!("`{key}`"))),
            "{key} is missing from the tables of docs/keybindings.md"
        );
    }
}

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
        press(&mut app, &db, KeyCode::Esc);
        app.set_feeds(vec![feed("A")]);
        press(&mut app, &db, KeyCode::Char('f'));
        render_at(&mut app, w, h);
        press(&mut app, &db, KeyCode::Char('x'));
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
    "[f] Manage feeds",
    "[/] Filter",
    "[T] Theme (dark)",
    "[d] Dates (rel)",
    "[?] Help",
    "[q] Quit",
];

// Regression: at 80x24 the counts of the sidebar and the end of the dates were cut.
for_sizes!(panels_show_whole_counts_and_dates, |w, h| {
        let db = Db::open_in_memory().unwrap();
        for (n, source) in ["This Week in Rust", "Lobsters"].into_iter().enumerate() {
            store(
                &db,
                NewItem {
                    guid: source.to_string(),
                    source_name: source.to_string(),
                    title: Some("A title long enough to fill the list whatever its width".to_string()),
                    fetched_at: chrono::Utc::now() - chrono::Duration::hours(n as i64 + 2),
                    ..test_item()
                },
            );
        }
        let screen = render_at(&mut loaded_app(&db), w, h);
        assert_eq!(screen.matches("(1/1)").count(), 2, "{w}x{h}: {screen}");
        for date in ["2h ago", "3h ago"] {
            assert!(screen.contains(date), "{w}x{h}: no {date} in {screen}");
        }
    }, min_80x24: (80, 24), mid_120x40: (120, 40), large_175x51: (175, 51));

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
    store(
        &db,
        NewItem {
            guid: "long".to_string(),
            source_name: "A".to_string(),
            title: Some("Long item".to_string()),
            summary: Some(summary.join("\n")),
            fetched_at: chrono::Utc::now(),
            ..test_item()
        },
    );
    db
}

fn detail_focused(db: &Db) -> App {
    let mut app = loaded_app(db);
    press(&mut app, db, KeyCode::Tab); // Items → Detail
    assert_eq!(app.focus, Focus::Detail);
    app
}

// Regression: the selected summary went through html2text on every frame (at
// least five a second, idle), milliseconds each for a 40 KB issue with tables.
#[test]
fn summary_text_is_converted_once_per_summary_and_width() {
    let db = db_with_long_summary(3);
    let mut app = loaded_app(&db);
    let view = &mut View::new(true);
    draw_with(view, &mut app, 100, 30);
    view.summary.as_mut().unwrap().text = "REUSED-TEXT".to_string();
    let screen = text_of(&draw_with(view, &mut app, 100, 30));
    assert!(screen.contains("REUSED-TEXT"), "converted again");

    // A summary the daemon refreshed under the same id is converted anew.
    app.items[0].summary = Some("<p>fresh text</p>".to_string());
    let screen = text_of(&draw_with(view, &mut app, 100, 30));
    assert!(screen.contains("fresh text"));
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
    assert!(screen.contains("Source:    A (RSS)"), "header still shown");
    assert!(screen.contains("summary line 3"), "content still shown");
}

// Regression: the bound must count wrapped lines — a single long paragraph
// wraps into many screen lines, and its end must stay reachable.
#[test]
fn detail_scroll_counts_wrapped_lines() {
    let db = Db::open_in_memory().unwrap();
    let words: Vec<String> = (1..=300).map(|i| format!("w{i}")).collect();
    store(
        &db,
        NewItem {
            guid: "wrapped".to_string(),
            source_name: "A".to_string(),
            title: Some("Wrapped item".to_string()),
            summary: Some(words.join(" ")),
            fetched_at: chrono::Utc::now(),
            ..test_item()
        },
    );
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
    store(
        db,
        NewItem {
            guid: format!(
                "{source}-{}",
                chrono::Utc::now().timestamp_nanos_opt().unwrap()
            ),
            source_name: source.to_string(),
            title: Some(format!("item from {source}")),
            fetched_at: chrono::Utc::now(),
            kind,
            ..test_item()
        },
    );
}

fn selected_entry(app: &App) -> String {
    match &app.sidebar_entries[app.source_row] {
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
        store(
            &db,
            NewItem {
                guid: format!("url-{i}"),
                source_name: "A".to_string(),
                title: Some(format!("item {i}")),
                url: Some(url.to_string()),
                published_at: Some(chrono::Utc::now() - chrono::Duration::minutes(i as i64)),
                fetched_at: chrono::Utc::now(),
                ..test_item()
            },
        );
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
        "https://",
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

// Web URLs keep opening, from o and from Enter alike, as they were read.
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
            "http://example.com/upper",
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
        status.contains("Not opened: not a web address"),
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
    let event = Event::Key(KeyEvent::new(code, modifiers));
    handle(event, app, db, Path::new(NO_CONFIG))
}

// Regression: text inputs ignored modifiers, so Ctrl+U (clear line, by habit)
// or Alt+B typed `u` or `b` into the filter.
#[test]
fn ctrl_and_alt_letters_are_not_typed_into_the_filter() {
    let db = db_with_titles(&["one"]);
    let mut app = loaded_app_with(&db, true);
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
    let mut app = loaded_app_with(&db, true);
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
    let app = loaded_app_with(&db, true);
    db.mark_read(app.items[0].id, true).unwrap();
    let mut app = loaded_app_with(&db, false);
    let screen = render(&mut app);
    assert!(screen.contains("All (1/2)"), "All count:\n{screen}");
    assert!(screen.contains("A (1/2)"), "source count:\n{screen}");
}

// Regression: `u` reloads read items too, which raised every source's item count,
// and a raised count was taken for new items: every source with read items flashed.
#[test]
fn toggling_read_items_does_not_flash_sources() {
    let db = db_with_titles(&["one", "two"]);
    let app = loaded_app_with(&db, true);
    db.mark_read(app.items[0].id, true).unwrap();
    let mut app = loaded_app_with(&db, false);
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
    let app = loaded_app_with(&db, true);
    for item in &app.items {
        db.mark_read(item.id, true).unwrap();
    }
    let mut app = loaded_app_with(&db, false);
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
    let mut app = loaded_app_with(&db, false);
    add_item(&db, "B", SourceKind::Rss);
    reload_items(&db, &mut app);
    assert!(
        app.highlight_sources.contains_key("B"),
        "{:?}",
        app.highlight_sources
    );
}

// ── keys ─────────────────────────────────────────────────────────────────

#[test]
fn a_filter_is_corrected_with_backspace_then_left_with_enter() {
    let db = db_with_titles(&["Rust news", "Rust again", "Go news"]);
    let mut app = loaded_app(&db);
    press(&mut app, &db, KeyCode::Char('/'));
    type_text(&mut app, &db, "rustt");
    press(&mut app, &db, KeyCode::Backspace);
    press(&mut app, &db, KeyCode::Enter);
    press(&mut app, &db, KeyCode::Char('j'));
    assert_eq!(app.filter_text, "rust", "j moves again, it is not typed");
    assert_eq!(app.item_row, 1);
}

#[test]
fn capital_g_goes_to_the_last_item() {
    let db = db_with_titles(&["one", "two", "three"]);
    let mut app = loaded_app(&db);
    press(&mut app, &db, KeyCode::Char('G'));
    assert_eq!(app.item_row, 2);
}

#[test]
fn u_shows_the_read_items_then_hides_them() {
    let db = db_with_titles(&["one", "two"]);
    let mut app = loaded_app_with(&db, false);
    db.mark_read(app.items[0].id, true).unwrap();
    for shown in [2, 1] {
        press(&mut app, &db, KeyCode::Char('u'));
        assert_eq!(app.filtered_items().len(), shown);
    }
}

#[test]
fn d_switches_between_relative_and_exact_dates() {
    let db = db_with_titles(&["one"]);
    let mut app = loaded_app(&db);
    let relative = app.relative_dates;
    for expected in [!relative, relative] {
        press(&mut app, &db, KeyCode::Char('d'));
        assert_eq!(app.relative_dates, expected);
    }
}

#[test]
fn h_hides_the_selected_source_from_the_sources_panel_only() {
    let db = db_with_titles(&["one"]);
    let mut app = loaded_app(&db);
    let is_a = |e: &SidebarEntry| matches!(e, SidebarEntry::Source(name) if name == "A");
    app.source_row = app.sidebar_entries.iter().position(is_a).unwrap();

    press(&mut app, &db, KeyCode::Char('h'));
    assert!(app.hidden_sources.is_empty(), "hidden from another panel");
    app.focus = Focus::Sources;
    press(&mut app, &db, KeyCode::Char('h'));
    assert!(app.hidden_sources.contains("A"));
}

// Regression: one item marked read and one new item in the same poll window left the
// source's count unchanged, so the new item was not highlighted.
#[test]
fn a_new_item_is_highlighted_even_when_another_was_read_meanwhile() {
    let db = db_with_titles(&["one"]);
    let mut app = loaded_app_with(&db, false);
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
    app.configured_feeds = Some(feeds.iter().map(|name| feed(name)).collect());
    app
}

fn feed(name: &str) -> FeedConfig {
    FeedConfig {
        name: name.to_string(),
        url: format!("https://example.com/{name}"),
        enabled: true,
    }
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
    app.set_feeds(vec![feed("A")]);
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
    app.set_feeds(vec![feed("A")]);
    reload_items(&db, &mut app);
    assert_eq!(
        app.source_filter, None,
        "an empty list filtered on a hidden source"
    );
}

// A disabled feed is paused, not removed: its history stays visible.
#[test]
fn a_paused_feed_is_still_shown() {
    let db = db_with_titles(&["kept"]);
    let mut app = app_with_config(&["A"]);
    app.configured_feeds.as_mut().unwrap()[0].enabled = false;
    reload_items(&db, &mut app);
    assert_eq!(app.items.len(), 1);
}

// ── feed text reaching the terminal ──────────────────────────────────────

// Titles and links are stored as the feed sent them; what keeps an escape
// sequence (ESC, BEL, the 8-bit CSI) in a title off the terminal is ratatui,
// which drops graphemes holding a control character when it builds spans and
// writes the buffer. This guards that assumption across ratatui upgrades.
#[test]
fn feed_titles_and_links_carry_no_control_characters_to_the_screen() {
    let db = Db::open_in_memory().unwrap();
    store(
        &db,
        NewItem {
            guid: "evil".to_string(),
            source_name: "A".to_string(),
            title: Some("Evil \u{1b}]52;c;Zm9v\u{7} title \u{9b}31m".to_string()),
            url: Some("https://example.com/\u{1b}[2J".to_string()),
            fetched_at: chrono::Utc::now(),
            ..test_item()
        },
    );
    let mut app = loaded_app(&db);
    let cells: String = buffer_at(&mut app, 120, 30)
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    let bad: Vec<char> = cells.chars().filter(|c| c.is_control()).collect();
    assert!(bad.is_empty(), "control characters on screen: {bad:?}");
    assert!(cells.contains("Evil"), "the title is still shown");
}

// Regression: the screen kept the terminal's background and default text color,
// so a theme meant for a light background was drawn on a dark one, and the
// reverse. Every cell, popups included, now carries the theme's colors.
#[test]
fn every_theme_paints_every_cell_including_popups() {
    use ratatui::style::Color;
    let db = db_with_titles(&["one", "two"]);
    for theme in ThemeMode::ALL {
        for popup in ["none", "help", "add feed", "feeds", "remove feed"] {
            let mut app = App::new(true, theme);
            reload_items(&db, &mut app);
            match popup {
                "help" => app.show_help = true,
                "add feed" => {
                    press(&mut app, &db, KeyCode::Char('+'));
                }
                "feeds" | "remove feed" => {
                    app.set_feeds(vec![feed("A")]);
                    press(&mut app, &db, KeyCode::Char('f'));
                    if popup == "remove feed" {
                        press(&mut app, &db, KeyCode::Char('x'));
                    }
                }
                _ => {}
            }
            let inherited = buffer_at(&mut app, 100, 30)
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
        let buffer = buffer_at(&mut app, 100, 30);
        let row: Vec<String> = (0..100)
            .map(|x| buffer[(x, 0)].symbol().to_string())
            .collect();
        let x = row.windows(6).position(|w| w.concat() == "Detail").unwrap() as u16;
        assert_eq!(
            buffer[(x, 0)].fg,
            View::new(true).palette(&app).fg,
            "{theme:?}"
        );
    }
}

// Popups are drawn over the list after clearing it: they too must let the terminal's
// background through, or they would show as blocks of another color.
#[test]
fn on_the_terminal_background_only_the_selection_and_the_status_bar_are_filled() {
    use ratatui::style::Color;
    let db = db_with_titles(&["one", "two"]);
    for popup in ["none", "help", "add feed"] {
        let mut app = loaded_app(&db);
        press(&mut app, &db, KeyCode::Char('b'));
        match popup {
            "help" => app.show_help = true,
            "add feed" => {
                press(&mut app, &db, KeyCode::Char('+'));
            }
            _ => {}
        }
        let palette = View::new(true).palette(&app);
        let buffer = buffer_at(&mut app, 100, 30);
        for cell in buffer.content() {
            assert!(
                [Color::Reset, palette.highlight_bg, palette.status_bg].contains(&cell.bg),
                "{popup}: {cell:?}"
            );
            assert_ne!(cell.fg, Color::Reset, "{popup}: {cell:?}");
        }
        assert_eq!(buffer[(50, 15)].bg, Color::Reset, "{popup}");
    }
}

// The keys came back only with the next key press.
#[test]
fn the_confirmation_of_a_background_change_goes_away_on_its_own() {
    let db = db_with_titles(&["one"]);
    let mut app = loaded_app(&db);
    press(&mut app, &db, KeyCode::Char('b'));
    let screen = render(&mut app);
    assert!(screen.contains("dark: on your terminal's background"));
    assert!(!screen.contains("[q] Quit"));

    let (_, shown) = app.confirmation.as_mut().unwrap();
    *shown = shown.checked_sub(Duration::from_secs(2)).unwrap();
    let screen = render(&mut app);
    assert!(!screen.contains("on your terminal's background"));
    assert!(screen.contains("[q] Quit"));
}

/// Starts ma-veille on the config file at `path`, presses `keys` and quits. Returns the
/// theme and the background color it started with.
fn session(path: &std::path::Path, keys: &str) -> (ThemeMode, Color) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let config: Config = text.parse().unwrap();
    let db = db_with_titles(&[]);
    let mut app = App::new(true, configured_theme(&config.app.theme).0);
    app.terminal_background =
        configured_terminal_background(&config.app.terminal_background, || None).0;
    app.look.backgrounds = config.app.backgrounds;
    let (start, shown) = (
        app.look.clone(),
        (app.look.theme, View::new(true).palette(&app).bg),
    );
    for key in keys.chars() {
        press(&mut app, &db, KeyCode::Char(key));
    }
    config::save_look(path, &start, &app.look).unwrap();
    shown
}

#[test]
fn the_last_theme_and_its_background_come_back_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    session(&path, "Tb"); // light, on the terminal's background
    assert_eq!(session(&path, "T"), (ThemeMode::Light, Color::Reset));
    let (theme, background) = session(&path, "TTTb"); // back to light, on its own
    assert_eq!(theme, ThemeMode::Nineties);
    assert_ne!(background, Color::Reset, "chosen for light only");
    let (theme, background) = session(&path, "");
    assert_eq!(theme, ThemeMode::Light);
    assert_ne!(background, Color::Reset);
}

#[test]
fn a_look_that_did_not_change_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    for keys in ["", "TTTT"] {
        session(&path, keys);
        assert!(!path.exists(), "{keys}");
    }
    // Shown in dark, but not the user's choice.
    std::fs::write(&path, "[app]\ntheme = \"drak\"\n").unwrap();
    session(&path, "");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text, "[app]\ntheme = \"drak\"\n");
}

// Regression: `g` and `G` moved through the items whatever the panel.
#[test]
fn g_goes_to_the_top_and_bottom_of_the_panel_in_focus() {
    let db = db_with_titles(&["one", "two"]);
    add_item(&db, "B", SourceKind::Rss);
    let mut app = loaded_app(&db);
    app.focus = Focus::Sources;
    press(&mut app, &db, KeyCode::Char('G'));
    assert_eq!(selected_entry(&app), "B");
    assert_eq!(app.item_row, 0);
    press(&mut app, &db, KeyCode::Char('g'));
    assert_eq!(app.source_row, 0);

    let db = db_with_long_summary(60);
    let mut app = detail_focused(&db);
    press(&mut app, &db, KeyCode::Char('G'));
    assert!(render_at(&mut app, 80, 24).contains("summary line 60"));
    press(&mut app, &db, KeyCode::Char('g'));
    assert_eq!(app.detail_scroll, 0);
}

// Regression: Ctrl+R marked an item read, Ctrl+U hid the read ones.
#[test]
fn letters_held_with_ctrl_or_alt_are_not_keys_of_the_app() {
    let db = db_with_titles(&["one"]);
    let mut app = loaded_app(&db);
    for modifier in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
        for key in ['r', 'u', 'd', '?', 'f', 'q'] {
            assert!(!press_with(&mut app, &db, KeyCode::Char(key), modifier));
        }
    }
    assert!(!app.items[0].read);
    assert!(app.show_read && app.relative_dates);
    assert!(!app.show_help && app.feeds_window.is_none());
}

// Regression: `o` did nothing, without a word.
#[test]
fn opening_an_item_without_a_link_says_so() {
    let db = db_with_titles(&["one"]);
    let mut app = loaded_app(&db);
    press(&mut app, &db, KeyCode::Char('o'));
    assert_eq!(app.status_message.as_deref(), Some("This item has no link"));
}

// Regression: nothing said that the read items were hidden.
#[test]
fn the_items_title_says_when_the_read_ones_are_hidden() {
    let db = db_with_titles(&["one"]);
    let mut app = loaded_app_with(&db, false);
    assert!(render(&mut app).contains(" Items (unread) "));
    app.show_read = true;
    assert!(!render(&mut app).contains("(unread)"));
}

/// The selected row and the first and last titles on the screen, `height` rows high.
fn list_window(view: &mut View, app: &mut App, height: u16) -> (String, String) {
    let buffer = draw_with(view, app, 140, height);
    let screen: Vec<String> = buffer
        .content()
        .chunks(140)
        .map(|row| row.iter().map(|c| c.symbol()).collect())
        .collect();
    let title = |row: &String| {
        row.split_whitespace()
            .find(|word| word.starts_with("n-"))
            .map(str::to_string)
    };
    let shown: Vec<String> = screen.iter().filter_map(title).collect();
    let selected = screen.iter().find(|row| row.contains("▶")).and_then(title);
    assert!(
        selected.is_some(),
        "the selected item is not shown: {screen:?}"
    );
    (
        shown.first().cloned().unwrap(),
        shown.last().cloned().unwrap(),
    )
}

#[test]
fn the_list_scrolls_no_more_than_the_selection_needs() {
    let titles: Vec<String> = (10..40).map(|n| format!("n-{n}")).collect();
    let titles: Vec<&str> = titles.iter().rev().map(String::as_str).collect();
    let db = db_with_titles(&titles);
    let mut app = loaded_app(&db);
    app.items.sort_by(|a, b| a.title.cmp(&b.title));
    let mut view = View::new(true);
    let window = |first: &str, last: &str| (first.to_string(), last.to_string());
    // 13 rows: 10 items, the borders and the status bar.
    assert_eq!(list_window(&mut view, &mut app, 13), window("n-10", "n-19"));
    app.item_row = 10;
    assert_eq!(list_window(&mut view, &mut app, 13), window("n-11", "n-20"));
    app.item_row = 5;
    assert_eq!(list_window(&mut view, &mut app, 13), window("n-11", "n-20"));
    app.jump_bottom();
    assert_eq!(list_window(&mut view, &mut app, 13), window("n-30", "n-39"));
    app.jump_top();
    assert_eq!(list_window(&mut view, &mut app, 13), window("n-10", "n-19"));
    // No room for a single row, then an empty list.
    draw_with(&mut view, &mut app, 140, 3);
    app.items.clear();
    draw_with(&mut view, &mut app, 140, 13);
}

// ── dates of the Detail panel ────────────────────────────────────────────

// Regression: the date shown was that of the fetch, whatever the age of the article.
#[test]
fn the_detail_tells_when_an_item_was_published_from_when_it_was_fetched() {
    let at = |day| {
        Local
            .with_ymd_and_hms(2026, 12, day, 9, 30, 0)
            .unwrap()
            .to_utc()
    };
    let mut s = Session::new("[[feeds]]\nname = \"A\"\nurl = \"https://a.example\"\n");
    let mut item = NewItem {
        source_name: "A".to_string(),
        published_at: Some(at(2)),
        fetched_at: at(18),
        ..test_item()
    };
    store(&s.db, item);
    s = s.reloaded();
    let screen = s.screen();
    assert!(screen.contains("Published: 2026-12-02 09:30"), "{screen}");
    assert!(screen.contains("Fetched:   2026-12-18 09:30"), "{screen}");

    // A feed may not date its items.
    item = NewItem {
        guid: "undated".to_string(),
        source_name: "A".to_string(),
        published_at: None,
        fetched_at: at(19),
        ..test_item()
    };
    store(&s.db, item);
    s = s.reloaded();
    s.press(KeyCode::Char('g')); // the selection stayed on the first item
    let screen = s.screen();
    assert!(!screen.contains("Published:"), "{screen}");
    assert!(screen.contains("Fetched:   2026-12-19 09:30"), "{screen}");
}
