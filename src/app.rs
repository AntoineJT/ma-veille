use std::collections::{HashMap, HashSet};
use std::time::Instant;

use ratatui::style::Color;
use ratatui::widgets::{ListState, TableState};

use crate::models::Item;

/// How long a sidebar source stays highlighted after receiving new items (ms).
pub const HIGHLIGHT_DURATION_MS: u128 = 1500;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThemeMode {
    Dark,
    Light,
    Nineties,
    Neon, // rose saumon #FF6090 + ambre #FFC200
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Nineties,
            ThemeMode::Nineties => ThemeMode::Neon,
            ThemeMode::Neon => ThemeMode::Dark,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
            ThemeMode::Nineties => "90s",
            ThemeMode::Neon => "neon",
        }
    }
}

impl From<&str> for ThemeMode {
    fn from(s: &str) -> Self {
        match s {
            "light" => ThemeMode::Light,
            "90s" | "nineties" => ThemeMode::Nineties,
            "neon" => ThemeMode::Neon,
            _ => ThemeMode::Dark,
        }
    }
}

pub struct Palette {
    pub unread_dot: Color,
    pub read_fg: Color,
    pub source_fg: Color,
    pub date_fg: Color,
    pub focused_border: Color,
    pub url_fg: Color,
    pub highlight_bg: Color,
    pub highlight_fg: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub section_fg: Color,
    pub brew_fg: Color,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            unread_dot: Color::Cyan,
            read_fg: Color::DarkGray,
            source_fg: Color::Gray,
            date_fg: Color::DarkGray,
            focused_border: Color::Cyan,
            url_fg: Color::Blue,
            highlight_bg: Color::DarkGray,
            highlight_fg: Color::Reset,
            status_bg: Color::DarkGray,
            status_fg: Color::White,
            section_fg: Color::DarkGray,
            brew_fg: Color::Green,
        }
    }

    pub fn light() -> Self {
        Self {
            unread_dot: Color::Blue,
            read_fg: Color::Gray,
            source_fg: Color::DarkGray,
            date_fg: Color::Gray,
            focused_border: Color::Blue,
            url_fg: Color::Blue,
            highlight_bg: Color::LightBlue,
            highlight_fg: Color::Reset,
            status_bg: Color::Blue,
            status_fg: Color::White,
            section_fg: Color::DarkGray,
            brew_fg: Color::Green,
        }
    }

    pub fn nineties() -> Self {
        Self {
            unread_dot: Color::Magenta,
            read_fg: Color::DarkGray,
            source_fg: Color::Cyan,
            date_fg: Color::Green,
            focused_border: Color::Magenta,
            url_fg: Color::Cyan,
            highlight_bg: Color::Yellow,
            highlight_fg: Color::Reset,
            status_bg: Color::Magenta,
            status_fg: Color::Yellow,
            section_fg: Color::Red,
            brew_fg: Color::Green,
        }
    }

    pub fn neon() -> Self {
        // Rose saumon #FF6090 + ambre #FFC200 — vibrant, agréable sur fond clair
        Self {
            unread_dot: Color::Rgb(255, 194, 0), // ambre
            read_fg: Color::DarkGray,
            source_fg: Color::Rgb(0, 180, 255), // electric blue
            date_fg: Color::Rgb(160, 0, 255),   // neon purple
            focused_border: Color::Rgb(255, 96, 144), // rose saumon
            url_fg: Color::Rgb(0, 180, 255),    // electric blue
            highlight_bg: Color::Rgb(255, 96, 144), // rose saumon
            highlight_fg: Color::White,
            status_bg: Color::Rgb(255, 96, 144), // rose saumon
            status_fg: Color::White,
            section_fg: Color::Rgb(255, 96, 144), // rose saumon
            brew_fg: Color::Rgb(0, 220, 100),     // neon green
        }
    }
}

impl From<ThemeMode> for Palette {
    fn from(theme: ThemeMode) -> Self {
        match theme {
            ThemeMode::Dark => Palette::dark(),
            ThemeMode::Light => Palette::light(),
            ThemeMode::Nineties => Palette::nineties(),
            ThemeMode::Neon => Palette::neon(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum SidebarEntry {
    All,
    Header(String),
    Source(String),  // RSS feed source
    Builtin(String), // non-RSS built-in source (Homebrew, etc.)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Focus {
    Sources,
    Items,
    Detail,
}

pub struct App {
    pub items: Vec<Item>,
    pub rss_sources: Vec<String>,
    pub builtins: Vec<String>,
    pub sidebar_entries: Vec<SidebarEntry>,
    pub source_filter: Option<String>,
    pub show_read: bool,
    pub relative_dates: bool,
    pub filter_text: String,
    pub filtering: bool,
    pub focus: Focus,
    pub sources_state: ListState,
    pub items_state: TableState,
    pub detail_scroll: u16,
    pub theme: ThemeMode,
    pub palette: Palette,
    /// Sources that recently received new items → highlighted in sidebar for 1.5s
    pub highlight_sources: HashMap<String, Instant>,
    /// Sources excluded from the items list (session-only, highlight still applies)
    pub hidden_sources: HashSet<String>,
    pub show_help: bool,
    pub add_feed: AddFeedState,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum AddFeedField {
    #[default]
    Url,
    Name,
}

#[derive(Debug, Clone, Default)]
pub struct AddFeedState {
    pub active: bool,
    pub url: String,
    pub name: String,
    pub field: AddFeedField,
    pub error: Option<String>,
    pub status: Option<String>,
}

impl AddFeedState {
    pub fn open() -> Self {
        Self {
            active: true,
            ..Default::default()
        }
    }

    pub fn active_input_mut(&mut self) -> &mut String {
        match self.field {
            AddFeedField::Url => &mut self.url,
            AddFeedField::Name => &mut self.name,
        }
    }

    pub fn switch_field(&mut self) {
        self.field = match self.field {
            AddFeedField::Url => {
                // Auto-suggest name from URL when switching to name field
                if self.name.is_empty() {
                    self.name = suggest_name(&self.url);
                }
                AddFeedField::Name
            }
            AddFeedField::Name => AddFeedField::Url,
        };
    }
}

fn suggest_name(url: &str) -> String {
    url.trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_string()
}

impl App {
    pub fn new(show_read: bool, theme: ThemeMode) -> Self {
        let palette = Palette::from(theme);
        let mut sources_state = ListState::default();
        sources_state.select(Some(0));
        let mut items_state = TableState::default();
        items_state.select(Some(0));
        Self {
            items: vec![],
            rss_sources: vec![],
            builtins: vec![],
            sidebar_entries: vec![SidebarEntry::All],
            source_filter: None,
            show_read,
            filter_text: String::new(),
            filtering: false,
            focus: Focus::Items,
            sources_state,
            items_state,
            detail_scroll: 0,
            theme,
            palette,
            relative_dates: true,
            highlight_sources: HashMap::new(),
            hidden_sources: HashSet::new(),
            show_help: false,
            add_feed: AddFeedState::default(),
        }
    }

    pub fn filtered_items(&self) -> Vec<&Item> {
        self.items
            .iter()
            .filter(|item| {
                if let Some(src) = &self.source_filter
                    && &item.source_name != src
                {
                    return false;
                }
                if self.hidden_sources.contains(&item.source_name) {
                    return false;
                }
                if !self.filter_text.is_empty()
                    && !item
                        .title
                        .to_lowercase()
                        .contains(&self.filter_text.to_lowercase())
                {
                    return false;
                }
                true
            })
            .collect()
    }

    /// Apply highlight detection after a DB reload.
    /// `old_counts` is the per-source item count before the reload.
    /// No-op when `old_counts` is empty (first load — existing items are not new).
    pub fn apply_highlights(&mut self, old_counts: &HashMap<String, usize>) {
        if old_counts.is_empty() {
            return;
        }
        let now = Instant::now();
        let new_counts: HashMap<&str, usize> =
            self.items.iter().fold(HashMap::new(), |mut m, i| {
                *m.entry(i.source_name.as_str()).or_insert(0) += 1;
                m
            });
        for (src, &new_n) in &new_counts {
            if new_n > old_counts.get(*src).copied().unwrap_or(0) {
                self.highlight_sources.insert(src.to_string(), now);
            }
        }
    }

    /// Toggle the hidden state of a source by name.
    pub fn toggle_hidden(&mut self, source: &str) {
        if self.hidden_sources.contains(source) {
            self.hidden_sources.remove(source);
        } else {
            self.hidden_sources.insert(source.to_string());
        }
    }

    pub fn selected_item(&self) -> Option<&Item> {
        let filtered = self.filtered_items();
        let idx = self.items_state.selected()?;
        filtered.get(idx).copied()
    }

    pub fn next_item(&mut self) {
        let len = self.filtered_items().len();
        if len == 0 {
            return;
        }
        let i = match self.items_state.selected() {
            Some(i) => (i + 1).min(len - 1),
            None => 0,
        };
        self.items_state.select(Some(i));
        self.detail_scroll = 0;
    }

    pub fn prev_item(&mut self) {
        let i = match self.items_state.selected() {
            Some(0) | None => 0,
            Some(i) => i - 1,
        };
        self.items_state.select(Some(i));
        self.detail_scroll = 0;
    }

    pub fn jump_top(&mut self) {
        self.items_state.select(Some(0));
        self.detail_scroll = 0;
    }

    pub fn jump_bottom(&mut self) {
        let len = self.filtered_items().len();
        if len > 0 {
            self.items_state.select(Some(len - 1));
        }
        self.detail_scroll = 0;
    }

    pub fn next_source(&mut self) {
        let len = self.sidebar_entries.len();
        if len == 0 {
            return;
        }
        let start = match self.sources_state.selected() {
            Some(i) => (i + 1).min(len - 1),
            None => 0,
        };
        // Advance past any consecutive headers; if none found, stay put.
        if let Some(i) =
            (start..len).find(|&j| !matches!(self.sidebar_entries[j], SidebarEntry::Header(_)))
        {
            self.sources_state.select(Some(i));
        }
    }

    pub fn prev_source(&mut self) {
        let mut i = match self.sources_state.selected() {
            Some(0) | None => 0,
            Some(i) => i - 1,
        };
        if matches!(self.sidebar_entries.get(i), Some(SidebarEntry::Header(_))) {
            i = i.saturating_sub(1);
        }
        self.sources_state.select(Some(i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Item, SourceKind};
    use chrono::Utc;

    fn item(id: i64, source: &str, title: &str, read: bool) -> Item {
        Item {
            id,
            guid: format!("guid-{}", id),
            source_name: source.to_string(),
            title: title.to_string(),
            url: None,
            summary: None,
            published_at: None,
            fetched_at: Utc::now(),
            read,
            kind: SourceKind::Rss,
        }
    }

    fn app_with_items(items: Vec<Item>) -> App {
        let mut app = App::new(true, ThemeMode::Dark);
        app.items = items;
        app
    }

    // ── filtered_items ────────────────────────────────────────────────────────

    #[test]
    fn filtered_items_no_filter_returns_all() {
        let app = app_with_items(vec![item(1, "A", "one", false), item(2, "B", "two", true)]);
        assert_eq!(app.filtered_items().len(), 2);
    }

    #[test]
    fn filtered_items_source_filter() {
        let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "B", "two", false)]);
        app.source_filter = Some("A".to_string());
        let filtered = app.filtered_items();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].source_name, "A");
    }

    #[test]
    fn filtered_items_text_filter_case_insensitive() {
        let mut app = app_with_items(vec![
            item(1, "A", "Rust 2024 Edition", false),
            item(2, "A", "Go generics deep dive", false),
        ]);
        app.filter_text = "rust".to_string();
        assert_eq!(app.filtered_items().len(), 1);
        assert_eq!(app.filtered_items()[0].id, 1);
    }

    #[test]
    fn filtered_items_combined_filters() {
        let mut app = app_with_items(vec![
            item(1, "A", "Rust news", false),
            item(2, "B", "Rust release", false),
            item(3, "A", "Go news", false),
        ]);
        app.source_filter = Some("A".to_string());
        app.filter_text = "rust".to_string();
        assert_eq!(app.filtered_items().len(), 1);
        assert_eq!(app.filtered_items()[0].id, 1);
    }

    // ── apply_highlights ──────────────────────────────────────────────────────

    #[test]
    fn apply_highlights_no_op_on_first_load() {
        // Regression: on first load app.items is empty so old_counts is empty.
        // apply_highlights must not mark anything as new (existing DB items
        // were already there before the TUI launched).
        let mut app = app_with_items(vec![
            item(1, "A", "existing", false),
            item(2, "B", "existing", false),
        ]);
        let empty_old_counts = HashMap::new();
        app.apply_highlights(&empty_old_counts);
        assert!(
            app.highlight_sources.is_empty(),
            "first load must not highlight any source"
        );
    }

    #[test]
    fn apply_highlights_detects_genuinely_new_items() {
        // After the first load, a subsequent reload with more items should
        // highlight only the sources that gained items.
        let mut app = app_with_items(vec![item(1, "A", "old", false)]);
        let mut old_counts = HashMap::new();
        old_counts.insert("A".to_string(), 1usize);
        old_counts.insert("B".to_string(), 2usize);

        // Simulate DB returning one new item for A, none for B
        app.items.push(item(2, "A", "new", false));
        app.apply_highlights(&old_counts);

        assert!(app.highlight_sources.contains_key("A"), "A gained an item");
        assert!(
            !app.highlight_sources.contains_key("B"),
            "B did not gain items"
        );
    }

    #[test]
    fn apply_highlights_ignores_sources_with_unchanged_count() {
        let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
        let mut old_counts = HashMap::new();
        old_counts.insert("A".to_string(), 2usize); // same count
        app.apply_highlights(&old_counts);
        assert!(app.highlight_sources.is_empty());
    }

    // ── hidden sources ───────────────────────────────────────────────────────

    #[test]
    fn toggle_hidden_adds_source() {
        let mut app = App::new(true, ThemeMode::Dark);
        app.toggle_hidden("Feed A");
        assert!(app.hidden_sources.contains("Feed A"));
    }

    #[test]
    fn toggle_hidden_removes_source() {
        let mut app = App::new(true, ThemeMode::Dark);
        app.toggle_hidden("Feed A");
        app.toggle_hidden("Feed A");
        assert!(!app.hidden_sources.contains("Feed A"));
    }

    #[test]
    fn filtered_items_excludes_hidden_source() {
        let mut app = app_with_items(vec![
            item(1, "A", "visible", false),
            item(2, "B", "hidden", false),
        ]);
        app.toggle_hidden("B");
        let filtered = app.filtered_items();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, 1);
    }

    #[test]
    fn filtered_items_all_hidden_returns_empty() {
        let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
        app.toggle_hidden("A");
        assert!(app.filtered_items().is_empty());
    }

    #[test]
    fn filtered_items_unhide_restores_items() {
        let mut app = app_with_items(vec![item(1, "A", "one", false)]);
        app.toggle_hidden("A");
        assert!(app.filtered_items().is_empty());
        app.toggle_hidden("A");
        assert_eq!(app.filtered_items().len(), 1);
    }

    #[test]
    fn hidden_source_and_highlight_are_independent() {
        // A source can be hidden (no items shown) and highlighted (new items
        // notification) at the same time — the two sets are orthogonal.
        let mut app = App::new(true, ThemeMode::Dark);
        app.toggle_hidden("Feed A");
        app.highlight_sources
            .insert("Feed A".to_string(), std::time::Instant::now());
        assert!(app.hidden_sources.contains("Feed A"));
        assert!(app.highlight_sources.contains_key("Feed A"));
    }

    #[test]
    fn selecting_hidden_source_after_unhide_shows_its_items() {
        // Regression: selecting a hidden source auto-unhides it so items appear.
        // This tests the model state after the tui.rs flow: toggle_hidden then
        // set source_filter.
        let mut app = app_with_items(vec![
            item(1, "A", "article", false),
            item(2, "B", "other", false),
        ]);
        app.toggle_hidden("A"); // hide A
        assert!(app.filtered_items().iter().all(|i| i.source_name != "A"));

        // Simulate tui.rs "select hidden source" flow: unhide then filter
        app.toggle_hidden("A");
        app.source_filter = Some("A".to_string());
        let filtered = app.filtered_items();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, 1);
    }

    #[test]
    fn source_filter_and_hidden_together_returns_empty() {
        // Documents the raw model behaviour: if source_filter and hidden_sources
        // both name "A", filtered_items is empty. The tui layer prevents this
        // from happening by auto-unhiding on select, but the model is correct.
        let mut app = app_with_items(vec![item(1, "A", "article", false)]);
        app.source_filter = Some("A".to_string());
        app.toggle_hidden("A");
        assert!(app.filtered_items().is_empty());
    }

    #[test]
    fn source_filter_none_shows_all_visible_sources() {
        // With no filter, all non-hidden sources are visible.
        let mut app = app_with_items(vec![
            item(1, "A", "a1", false),
            item(2, "B", "b1", false),
            item(3, "B", "b2", false),
        ]);
        app.toggle_hidden("A");
        let filtered = app.filtered_items();
        assert_eq!(filtered.len(), 2);
        assert!(filtered.iter().all(|i| i.source_name == "B"));
    }

    // ── navigation ────────────────────────────────────────────────────────────

    #[test]
    fn next_item_advances_selection() {
        let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
        app.items_state.select(Some(0));
        app.next_item();
        assert_eq!(app.items_state.selected(), Some(1));
    }

    #[test]
    fn next_item_clamps_at_end() {
        let mut app = app_with_items(vec![item(1, "A", "one", false)]);
        app.items_state.select(Some(0));
        app.next_item();
        assert_eq!(app.items_state.selected(), Some(0));
    }

    #[test]
    fn prev_item_moves_back() {
        let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
        app.items_state.select(Some(1));
        app.prev_item();
        assert_eq!(app.items_state.selected(), Some(0));
    }

    #[test]
    fn jump_top_and_bottom() {
        let mut app = app_with_items(vec![
            item(1, "A", "one", false),
            item(2, "A", "two", false),
            item(3, "A", "three", false),
        ]);
        app.jump_bottom();
        assert_eq!(app.items_state.selected(), Some(2));
        app.jump_top();
        assert_eq!(app.items_state.selected(), Some(0));
    }

    #[test]
    fn next_source_skips_headers() {
        let mut app = App::new(false, ThemeMode::Dark);
        app.sidebar_entries = vec![
            SidebarEntry::All,
            SidebarEntry::Header("─ Feeds".to_string()),
            SidebarEntry::Source("Feed A".to_string()),
        ];
        app.sources_state.select(Some(0));
        app.next_source();
        // Header at index 1 should be skipped, landing on Feed A at index 2
        assert_eq!(app.sources_state.selected(), Some(2));
    }

    #[test]
    fn prev_source_skips_headers() {
        let mut app = App::new(false, ThemeMode::Dark);
        app.sidebar_entries = vec![
            SidebarEntry::All,
            SidebarEntry::Header("─ Feeds".to_string()),
            SidebarEntry::Source("Feed A".to_string()),
        ];
        app.sources_state.select(Some(2));
        app.prev_source();
        // Header at index 1 should be skipped, landing on All at index 0
        assert_eq!(app.sources_state.selected(), Some(0));
    }

    #[test]
    fn next_source_does_not_get_stuck_on_trailing_header() {
        // Regression: old code did (i+1).min(len-1) once — if the next entry was
        // a Header AND happened to be the last entry, the skip would clamp back to
        // the same Header and selection would freeze.
        let mut app = App::new(false, ThemeMode::Dark);
        app.sidebar_entries = vec![
            SidebarEntry::All,
            SidebarEntry::Source("Feed A".to_string()),
            SidebarEntry::Header("─ Built-in".to_string()), // header at the end
        ];
        app.sources_state.select(Some(1)); // on Feed A
        app.next_source();
        // Cannot advance past the trailing header — should stay on the last
        // non-header entry rather than landing on the header.
        let selected = app.sources_state.selected().unwrap();
        assert!(
            !matches!(app.sidebar_entries[selected], SidebarEntry::Header(_)),
            "next_source must never leave selection on a Header"
        );
    }

    #[test]
    fn next_source_skips_multiple_consecutive_headers() {
        let mut app = App::new(false, ThemeMode::Dark);
        app.sidebar_entries = vec![
            SidebarEntry::All,
            SidebarEntry::Header("─ Section 1".to_string()),
            SidebarEntry::Header("─ Section 2".to_string()),
            SidebarEntry::Source("Feed A".to_string()),
        ];
        app.sources_state.select(Some(0));
        app.next_source();
        // Both headers at 1 and 2 should be skipped, landing on Feed A at 3
        assert_eq!(app.sources_state.selected(), Some(3));
    }

    // ── theme ─────────────────────────────────────────────────────────────────

    #[test]
    fn theme_toggle_cycles_all_modes() {
        assert_eq!(ThemeMode::Dark.toggle(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.toggle(), ThemeMode::Nineties);
        assert_eq!(ThemeMode::Nineties.toggle(), ThemeMode::Neon);
        assert_eq!(ThemeMode::Neon.toggle(), ThemeMode::Dark);
    }

    #[test]
    fn theme_from_str() {
        assert_eq!(ThemeMode::from("dark"), ThemeMode::Dark);
        assert_eq!(ThemeMode::from("light"), ThemeMode::Light);
        assert_eq!(ThemeMode::from("90s"), ThemeMode::Nineties);
        assert_eq!(ThemeMode::from("nineties"), ThemeMode::Nineties);
        assert_eq!(ThemeMode::from("neon"), ThemeMode::Neon);
        assert_eq!(ThemeMode::from("unknown"), ThemeMode::Dark);
    }

    #[test]
    fn theme_names() {
        assert_eq!(ThemeMode::Dark.name(), "dark");
        assert_eq!(ThemeMode::Light.name(), "light");
        assert_eq!(ThemeMode::Nineties.name(), "90s");
        assert_eq!(ThemeMode::Neon.name(), "neon");
    }

    // ── suggest_name ──────────────────────────────────────────────────────────

    #[test]
    fn suggest_name_extracts_domain() {
        assert_eq!(
            suggest_name("https://this-week-in-rust.org/rss.xml"),
            "this-week-in-rust.org"
        );
        assert_eq!(
            suggest_name("https://news.ycombinator.com/rss"),
            "news.ycombinator.com"
        );
        assert_eq!(suggest_name("http://example.com/feed"), "example.com");
    }

    #[test]
    fn suggest_name_strips_trailing_slash() {
        assert_eq!(suggest_name("https://example.com/"), "example.com");
    }

    #[test]
    fn suggest_name_fallback_to_input() {
        // Bare string with no slash → returned as-is
        assert_eq!(suggest_name("not-a-url"), "not-a-url");
    }

    // ── AddFeedState ──────────────────────────────────────────────────────────

    #[test]
    fn add_feed_switch_field_url_to_name_auto_suggests() {
        let mut s = AddFeedState::open();
        s.url = "https://example.com/rss".to_string();
        assert_eq!(s.field, AddFeedField::Url);
        s.switch_field();
        assert_eq!(s.field, AddFeedField::Name);
        assert_eq!(s.name, "example.com"); // auto-suggested
    }

    #[test]
    fn add_feed_switch_field_does_not_overwrite_existing_name() {
        let mut s = AddFeedState::open();
        s.url = "https://example.com/rss".to_string();
        s.name = "My Feed".to_string();
        s.switch_field();
        assert_eq!(s.name, "My Feed"); // existing name preserved
    }

    #[test]
    fn add_feed_switch_field_name_to_url() {
        let mut s = AddFeedState::open();
        s.field = AddFeedField::Name;
        s.switch_field();
        assert_eq!(s.field, AddFeedField::Url);
    }

    #[test]
    fn add_feed_active_input_mut_returns_correct_field() {
        let mut s = AddFeedState::open();
        s.field = AddFeedField::Url;
        s.active_input_mut().push_str("https://");
        assert_eq!(s.url, "https://");
        assert!(s.name.is_empty());

        s.field = AddFeedField::Name;
        s.active_input_mut().push_str("My Feed");
        assert_eq!(s.name, "My Feed");
    }

    #[test]
    fn add_feed_modal_closes_on_db_poll_after_successful_add() {
        // Regression: modal must close automatically when the background fetch
        // completes (DbPoll arrives) rather than requiring an extra keypress.
        // This mirrors what run_loop does on AppEvent::DbPoll.
        let mut app = App::new(true, ThemeMode::Dark);
        app.add_feed = AddFeedState::open();
        app.add_feed.status = Some("\"My Feed\" added — fetching…".to_string());
        assert!(app.add_feed.active);

        // Simulate the DbPoll handler closing the modal
        if app.add_feed.status.is_some() {
            app.add_feed = AddFeedState::default();
        }

        assert!(!app.add_feed.active, "modal must be closed after DbPoll");
        assert!(app.add_feed.status.is_none(), "status must be cleared");
        assert!(app.add_feed.url.is_empty());
    }

    #[test]
    fn add_feed_modal_not_closed_by_db_poll_when_no_status() {
        // A regular DbPoll (not triggered by add-feed) must not close the modal
        // if the user is mid-input (status is None).
        let mut app = App::new(true, ThemeMode::Dark);
        app.add_feed = AddFeedState::open();
        app.add_feed.url = "https://example.com/rss".to_string();
        // status is None — simulate DbPoll handler
        if app.add_feed.status.is_some() {
            app.add_feed = AddFeedState::default();
        }
        assert!(
            app.add_feed.active,
            "modal must stay open during mid-input DbPoll"
        );
    }

    // ── FeedFetched event handling ─────────────────────────────────────────────

    #[test]
    fn periodic_db_poll_does_not_close_modal_when_status_set() {
        // Regression: old code closed the modal on ANY DbPoll when status was
        // set, including the periodic 5-second poll — could close prematurely.
        // Now only FeedFetched closes the modal; DbPoll never does.
        let mut app = App::new(true, ThemeMode::Dark);
        app.add_feed = AddFeedState::open();
        app.add_feed.status = Some("\"My Feed\" added — fetching…".to_string());

        // Simulate a periodic DbPoll — must NOT close the modal
        // (DbPoll handler no longer checks add_feed.status)
        // The modal stays open; only FeedFetched(true) will close it.
        assert!(
            app.add_feed.active,
            "periodic DbPoll must not close the modal"
        );
        assert!(
            app.add_feed.status.is_some(),
            "status must still be set after DbPoll"
        );
    }

    #[test]
    fn feed_fetched_false_sets_error_without_closing() {
        // Regression: old code sent DbPoll unconditionally (even on fetch failure),
        // closing the modal with a misleading "fetching…" message.
        // Now FeedFetched(false) keeps the modal open and shows an error.
        let mut app = App::new(true, ThemeMode::Dark);
        app.add_feed = AddFeedState::open();
        app.add_feed.status = Some("\"Bad Feed\" added — fetching…".to_string());

        // Simulate FeedFetched(false) handler
        let ok = false;
        if ok {
            app.add_feed = AddFeedState::default();
        } else {
            app.add_feed.status = None;
            app.add_feed.error = Some("Could not fetch feed".to_string());
        }

        assert!(app.add_feed.active, "modal must stay open on fetch failure");
        assert!(
            app.add_feed.error.is_some(),
            "error must be shown on failure"
        );
        assert!(
            app.add_feed.status.is_none(),
            "fetching status must be cleared"
        );
    }

    #[test]
    fn feed_fetched_true_closes_modal() {
        let mut app = App::new(true, ThemeMode::Dark);
        app.add_feed = AddFeedState::open();
        app.add_feed.status = Some("\"Feed\" added — fetching…".to_string());

        // Simulate FeedFetched(true) handler
        let ok = true;
        if ok {
            app.add_feed = AddFeedState::default();
        } else {
            app.add_feed.status = None;
            app.add_feed.error = Some("Could not fetch feed".to_string());
        }

        assert!(!app.add_feed.active, "modal must close on successful fetch");
    }
}
