// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use chrono::{DateTime, Utc};

use ratatui::style::Color;
use ratatui::widgets::{ListState, TableState};

use crate::shared::db::Db;
use crate::shared::models::{Item, SourceKind};

/// How long a sidebar source stays highlighted after receiving new items (ms).
pub const HIGHLIGHT_DURATION_MS: u128 = 1500;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThemeMode {
    Dark,
    Light,
    Nineties,
    Neon,
}

impl ThemeMode {
    /// Every theme, in the order `T` cycles through them.
    pub const ALL: [ThemeMode; 4] = [
        ThemeMode::Dark,
        ThemeMode::Light,
        ThemeMode::Nineties,
        ThemeMode::Neon,
    ];

    pub fn toggle(self) -> Self {
        let next = Self::ALL
            .iter()
            .position(|&t| t == self)
            .map_or(0, |i| i + 1);
        Self::ALL[next % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
            ThemeMode::Nineties => "90s",
            ThemeMode::Neon => "neon",
        }
    }

    /// The theme a `config.toml` name stands for; `None` for an unknown name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    /// Background of the whole screen, and the text color on it: each theme paints
    /// its own rather than inheriting the terminal's.
    pub bg: Color,
    pub fg: Color,
    /// Borders of the panels that do not have focus.
    pub border_fg: Color,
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
    // Every color is RGB: named ANSI colors are remapped by each terminal's own
    // palette, and the background is the theme's, not the terminal's. Text is at
    // least 4.5:1 against what it is drawn on, indicators 3:1 (tested below), except
    // in neon, whose accents are kept as designed.

    pub fn dark() -> Self {
        Self {
            bg: Color::Rgb(28, 28, 30),
            fg: Color::Rgb(220, 220, 222),
            border_fg: Color::Rgb(88, 88, 95),
            unread_dot: Color::Rgb(0, 200, 220),
            read_fg: Color::Rgb(138, 138, 142),
            source_fg: Color::Rgb(190, 190, 195),
            date_fg: Color::Rgb(138, 138, 142),
            focused_border: Color::Rgb(0, 200, 220),
            url_fg: Color::Rgb(110, 170, 255),
            highlight_bg: Color::Rgb(60, 62, 72),
            highlight_fg: Color::Rgb(245, 245, 245),
            status_bg: Color::Rgb(50, 52, 60),
            status_fg: Color::Rgb(235, 235, 235),
            section_fg: Color::Rgb(138, 138, 142),
            brew_fg: Color::Rgb(90, 200, 120),
        }
    }

    pub fn light() -> Self {
        Self {
            bg: Color::Rgb(250, 250, 250),
            fg: Color::Rgb(30, 30, 30),
            border_fg: Color::Rgb(175, 175, 175),
            unread_dot: Color::Rgb(0, 95, 210),
            read_fg: Color::Rgb(105, 105, 105),
            source_fg: Color::Rgb(70, 70, 70),
            date_fg: Color::Rgb(105, 105, 105),
            focused_border: Color::Rgb(0, 95, 210),
            url_fg: Color::Rgb(0, 85, 190),
            highlight_bg: Color::Rgb(210, 228, 252),
            highlight_fg: Color::Rgb(20, 20, 20),
            status_bg: Color::Rgb(0, 95, 210),
            status_fg: Color::Rgb(255, 255, 255),
            section_fg: Color::Rgb(105, 105, 105),
            brew_fg: Color::Rgb(0, 125, 50),
        }
    }

    /// The 16-color CGA palette on black.
    pub fn nineties() -> Self {
        Self {
            bg: Color::Rgb(0, 0, 0),
            fg: Color::Rgb(170, 170, 170),
            border_fg: Color::Rgb(85, 85, 85),
            unread_dot: Color::Rgb(255, 85, 255),
            read_fg: Color::Rgb(128, 128, 128),
            source_fg: Color::Rgb(85, 255, 255),
            date_fg: Color::Rgb(85, 255, 85),
            focused_border: Color::Rgb(255, 85, 255),
            url_fg: Color::Rgb(85, 255, 255),
            highlight_bg: Color::Rgb(255, 255, 85),
            highlight_fg: Color::Rgb(0, 0, 0),
            status_bg: Color::Rgb(170, 0, 170),
            status_fg: Color::Rgb(255, 255, 85),
            section_fg: Color::Rgb(255, 85, 85),
            brew_fg: Color::Rgb(85, 255, 85),
        }
    }

    /// Rose #FF6090, amber #FFC200, electric blue and neon purple on white. Its
    /// accents are kept as designed rather than darkened for contrast: the one theme
    /// exempt from the contrast rule below, by choice.
    pub fn neon() -> Self {
        Self {
            bg: Color::Rgb(255, 255, 255),
            fg: Color::Rgb(29, 29, 29),
            border_fg: Color::Rgb(29, 29, 29),
            unread_dot: Color::Rgb(255, 194, 0),
            read_fg: Color::Rgb(129, 131, 131),
            source_fg: Color::Rgb(0, 180, 255),
            date_fg: Color::Rgb(160, 0, 255),
            focused_border: Color::Rgb(255, 96, 144),
            url_fg: Color::Rgb(0, 180, 255),
            highlight_bg: Color::Rgb(255, 96, 144),
            highlight_fg: Color::Rgb(255, 255, 255),
            status_bg: Color::Rgb(255, 96, 144),
            status_fg: Color::Rgb(255, 255, 255),
            section_fg: Color::Rgb(255, 96, 144),
            brew_fg: Color::Rgb(0, 220, 100),
        }
    }
}

impl Palette {
    /// The theme's palette for a terminal with or without 24-bit color.
    pub fn for_terminal(theme: ThemeMode, true_color: bool) -> Self {
        let p = Palette::from(theme);
        if true_color { p } else { p.map(nearest_256) }
    }

    /// Every color of the palette, `f` applied to each.
    fn map(self, mut f: impl FnMut(Color) -> Color) -> Self {
        Self {
            bg: f(self.bg),
            fg: f(self.fg),
            border_fg: f(self.border_fg),
            unread_dot: f(self.unread_dot),
            read_fg: f(self.read_fg),
            source_fg: f(self.source_fg),
            date_fg: f(self.date_fg),
            focused_border: f(self.focused_border),
            url_fg: f(self.url_fg),
            highlight_bg: f(self.highlight_bg),
            highlight_fg: f(self.highlight_fg),
            status_bg: f(self.status_bg),
            status_fg: f(self.status_fg),
            section_fg: f(self.section_fg),
            brew_fg: f(self.brew_fg),
        }
    }

    /// Every color of the palette, for the tests that check them all.
    #[cfg(test)]
    fn colors(self) -> Vec<Color> {
        let mut all = Vec::new();
        self.map(|c| {
            all.push(c);
            c
        });
        all
    }
}

/// The xterm 256-color entry closest to `c`, for terminals without 24-bit color.
/// Searches the 6×6×6 color cube (16–231) and the gray ramp (232–255), the entries
/// whose RGB values xterm defines; 0–15 are left out, as every terminal remaps them.
pub fn nearest_256(c: Color) -> Color {
    let Color::Rgb(r, g, b) = c else { return c };
    let dist = |(x, y, z): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        d(r, x) + d(g, y) + d(b, z)
    };
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |v: u8| {
        (0..6)
            .min_by_key(|&i| (LEVELS[i] as i32 - v as i32).abs())
            .unwrap_or_default()
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let cube_index = 16 + 36 * ri + 6 * gi + bi;
    let gray_step = ((r as u32 + g as u32 + b as u32) / 3).saturating_sub(8) / 10;
    let gray_step = gray_step.min(23) as u8;
    let v = 8 + 10 * gray_step;
    if dist((v, v, v)) < dist(cube) {
        Color::Indexed(232 + gray_step)
    } else {
        Color::Indexed(cube_index as u8)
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
/// What a reload reads from the database, as plain data. Each part is read on its own:
/// one that fails carries the message for the status bar.
pub struct Reload {
    pub newest_id: Option<i64>,
    pub items: Result<Vec<Item>, String>,
    pub counts: Result<HashMap<String, (usize, usize)>, String>,
    /// RSS sources, then built-in ones, each sorted by name.
    pub sources: Result<(Vec<String>, Vec<String>), String>,
}

impl Reload {
    pub fn read(db: &Db, show_read: bool) -> Self {
        Self {
            // Read before the items: one the daemon inserts in between stays newer than
            // it, so it is highlighted on the next poll instead of never.
            newest_id: db.max_item_id().ok().flatten(),
            // Every source: filtering by source happens in memory (`filtered_items`).
            items: db
                .load_items(show_read)
                .map_err(|e| format!("Could not load items: {e}")),
            counts: db
                .source_counts()
                .map_err(|e| format!("Could not count items: {e}")),
            sources: db
                .source_names_by_kind()
                .map_err(|e| format!("Could not load sources: {e}")),
        }
    }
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

/// The Detail panel's summary as last converted to text, with what it was converted
/// from: the panel is drawn several times a second, and an HTML summary of 40 KB takes
/// milliseconds to lay out.
pub struct RenderedSummary {
    pub summary: String,
    pub width: usize,
    pub text: String,
}

pub struct App {
    pub items: Vec<Item>,
    pub sidebar_entries: Vec<SidebarEntry>,
    pub source_filter: Option<String>,
    pub show_read: bool,
    pub relative_dates: bool,
    /// The time relative dates count from; `None`, the clock. Fixed by the README
    /// screenshots, so they read "2h ago" whatever the day they are drawn.
    pub fixed_now: Option<DateTime<Utc>>,
    pub filter_text: String,
    pub filtering: bool,
    pub focus: Focus,
    pub sources_state: ListState,
    pub items_state: TableState,
    pub detail_scroll: u16,
    pub theme: ThemeMode,
    pub palette: Palette,
    /// Whether the terminal shows 24-bit color; without it the palette is reduced to
    /// the 256 xterm colors.
    pub true_color: bool,
    /// Sources that recently received new items → highlighted in sidebar for 1.5s
    pub highlight_sources: HashMap<String, Instant>,
    /// Highest item id loaded so far; `None` until the first load. Ids only grow, so an
    /// item above it is new, whatever the read filter or the counts did meanwhile.
    pub last_seen_id: Option<i64>,
    /// Cache of the selected item's summary text, see [`RenderedSummary`].
    pub rendered_summary: std::cell::RefCell<Option<RenderedSummary>>,
    /// Per source: (unread, total) over the whole database, for the sidebar
    pub source_counts: HashMap<String, (usize, usize)>,
    /// Sources excluded from the items list (session-only, highlight still applies)
    pub hidden_sources: HashSet<String>,
    /// Names of the feeds in config.toml; RSS sources outside it are not shown (their
    /// items stay in the DB). `None` shows every source, as before the config is read.
    pub configured_feeds: Option<HashSet<String>>,
    pub show_help: bool,
    /// One-off explanation shown in the status bar until the next key press
    pub status_message: Option<String>,
    /// First visible line of the help overlay, when it is taller than the terminal
    pub help_scroll: u16,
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
    /// Called on every DbPoll: once the feed is confirmed added (`status` set), the
    /// daemon has had a poll to pick it up, so the modal closes. Mid-input, it stays.
    pub fn close_if_confirmed(&mut self) {
        if self.status.is_some() {
            *self = AddFeedState::default();
        }
    }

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
        let palette = Palette::for_terminal(theme, true);
        let mut sources_state = ListState::default();
        sources_state.select(Some(0));
        let mut items_state = TableState::default();
        items_state.select(Some(0));
        Self {
            items: vec![],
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
            true_color: true,
            relative_dates: true,
            fixed_now: None,
            highlight_sources: HashMap::new(),
            last_seen_id: None,
            rendered_summary: std::cell::RefCell::new(None),
            source_counts: HashMap::new(),
            hidden_sources: HashSet::new(),
            configured_feeds: None,
            show_help: false,
            status_message: None,
            help_scroll: 0,
            add_feed: AddFeedState::default(),
        }
    }

    /// Switches the theme or the terminal's color depth. After startup the palette
    /// is only set here, so it always matches both.
    pub fn set_theme(&mut self, theme: ThemeMode, true_color: bool) {
        self.theme = theme;
        self.true_color = true_color;
        self.palette = Palette::for_terminal(theme, true_color);
    }

    pub fn filtered_items(&self) -> Vec<&Item> {
        self.filtered().collect()
    }

    /// The items shown in the list, in order; lazy, so `selected_item` stops at the
    /// selection instead of collecting every match.
    fn filtered(&self) -> impl Iterator<Item = &Item> {
        let needle = self.filter_text.to_lowercase();
        self.items.iter().filter(move |item| {
            self.source_filter
                .as_ref()
                .is_none_or(|src| &item.source_name == src)
                && !self.hidden_sources.contains(&item.source_name)
                && (needle.is_empty() || item.title.to_lowercase().contains(&needle))
        })
    }

    /// Apply highlight detection after a DB reload: every source with an item above the
    /// highest id seen before the reload got new items. Then remembers the new highest id.
    /// No-op on the first load (`last_seen_id` is `None`): existing items are not new.
    ///
    /// `newest_id` is the newest id in the DB, read items included: with read items
    /// hidden, the loaded ones alone would let a read item pass for new once shown.
    pub fn apply_highlights(&mut self, newest_id: Option<i64>) {
        let loaded_max = self.items.iter().map(|i| i.id).max().max(newest_id);
        if let Some(seen) = self.last_seen_id {
            let now = Instant::now();
            for item in self.items.iter().filter(|i| i.id > seen) {
                self.highlight_sources.insert(item.source_name.clone(), now);
            }
        }
        self.last_seen_id = Some(self.last_seen_id.unwrap_or(0).max(loaded_max.unwrap_or(0)));
    }

    /// Toggle the hidden state of a source by name.
    /// The time relative dates count from.
    pub fn now(&self) -> DateTime<Utc> {
        self.fixed_now.unwrap_or_else(Utc::now)
    }

    /// Hides or shows `source`. Hiding the source the list is filtered on drops the
    /// filter, which would otherwise show an empty list.
    pub fn toggle_hidden(&mut self, source: &str) {
        if self.hidden_sources.contains(source) {
            self.hidden_sources.remove(source);
        } else {
            self.hidden_sources.insert(source.to_string());
            if self.source_filter.as_deref() == Some(source) {
                self.source_filter = None;
            }
        }
    }

    /// The source of the selected sidebar entry; `None` on All or a section header.
    pub fn selected_sidebar_source(&self) -> Option<&str> {
        match self
            .sidebar_entries
            .get(self.sources_state.selected().unwrap_or(0))?
        {
            SidebarEntry::Source(name) | SidebarEntry::Builtin(name) => Some(name),
            SidebarEntry::All | SidebarEntry::Header(_) => None,
        }
    }

    /// Filters the item list on the selected sidebar entry (All clears the filter) and
    /// moves to the list's top. Returns false, changing nothing, on a section header.
    pub fn filter_on_selected_source(&mut self) -> bool {
        let source = match self
            .sidebar_entries
            .get(self.sources_state.selected().unwrap_or(0))
        {
            Some(SidebarEntry::All) => None,
            Some(SidebarEntry::Source(name) | SidebarEntry::Builtin(name)) => Some(name.clone()),
            Some(SidebarEntry::Header(_)) | None => return false,
        };
        // Selecting a hidden source means wanting to see it.
        if let Some(name) = &source {
            self.hidden_sources.remove(name);
        }
        self.source_filter = source;
        self.focus = Focus::Items;
        self.jump_top();
        self.clamp_item_selection();
        true
    }

    /// Marks item `id` read or unread in the list, and moves its source's unread count
    /// with it: the counts come from the database at each poll, the list follows at once.
    pub fn set_read(&mut self, id: i64, read: bool) {
        let Some(item) = self.items.iter_mut().find(|x| x.id == id) else {
            return;
        };
        if item.read == read {
            return;
        }
        item.read = read;
        if let Some((unread, _)) = self.source_counts.get_mut(&item.source_name) {
            *unread = if read {
                unread.saturating_sub(1)
            } else {
                *unread + 1
            };
        }
    }

    /// Takes in what a reload read from the database. A part that could not be read
    /// leaves the current value, and its error goes to the status bar.
    pub fn apply_reload(&mut self, reload: Reload) {
        match reload.items {
            Ok(items) => self.items = items,
            Err(e) => self.status_message = Some(e),
        }
        match reload.counts {
            Ok(counts) => self.source_counts = counts,
            Err(e) => self.status_message = Some(e),
        }
        // Highlight sources that gained new items (skipped on first load). Before hiding
        // removed feeds: a feed added back to the config brings old items, not new ones.
        self.apply_highlights(reload.newest_id);

        // Feeds removed from config.toml are not shown; their items stay in the DB.
        // Built-in sources (Homebrew) have no [[feeds]] entry and are always shown.
        if let Some(configured) = &self.configured_feeds {
            self.items
                .retain(|i| i.kind != SourceKind::Rss || configured.contains(&i.source_name));
        }
        self.highlight_sources
            .retain(|_, t| t.elapsed().as_millis() < HIGHLIGHT_DURATION_MS);
        match reload.sources {
            Ok((rss, builtins)) => self.apply_sources(rss, builtins),
            Err(e) => self.status_message = Some(e),
        }
        self.clamp_item_selection();
    }

    fn apply_sources(&mut self, mut rss: Vec<String>, builtins: Vec<String>) {
        if let Some(configured) = &self.configured_feeds {
            rss.retain(|name| configured.contains(name));
            self.source_counts
                .retain(|name, _| configured.contains(name) || builtins.contains(name));
        }
        // The list is rebuilt in alphabetical order, so a new source can shift the
        // selected one: keep the cursor on the same entry, not the same row.
        let selected = self
            .sources_state
            .selected()
            .and_then(|i| self.sidebar_entries.get(i))
            .map(sidebar_key);
        self.sidebar_entries = build_sidebar_entries(&rss, &builtins);
        if let Some(i) = selected.and_then(|key| {
            self.sidebar_entries
                .iter()
                .position(|e| sidebar_key(e) == key)
        }) {
            self.sources_state.select(Some(i));
        } else if let Some(i) = self.sources_state.selected() {
            // The selected source is gone: stay on the same row, within the list.
            self.sources_state
                .select(Some(i.min(self.sidebar_entries.len().saturating_sub(1))));
        }
        // A filter on a source no longer listed would show an empty list.
        if self
            .source_filter
            .as_ref()
            .is_some_and(|f| !rss.contains(f) && !builtins.contains(f))
        {
            self.source_filter = None;
        }
    }

    /// Keeps the item selection within the filtered list.
    fn clamp_item_selection(&mut self) {
        let len = self.filtered().count();
        if len == 0 {
            self.items_state.select(None);
        } else {
            match self.items_state.selected() {
                None => self.items_state.select(Some(0)),
                Some(i) if i >= len => self.items_state.select(Some(len - 1)),
                Some(_) => {}
            }
        }
    }

    pub fn selected_item(&self) -> Option<&Item> {
        let idx = self.items_state.selected()?;
        self.filtered().nth(idx)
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
    use crate::shared::models::{Item, SourceKind};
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

    // ── reload and sidebar actions, without a database ────────────────────────

    /// What the database would return for `items`: counts per source (unread, total),
    /// and source names by kind.
    fn reload_of(items: Vec<Item>) -> Reload {
        let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
        for i in &items {
            let c = counts.entry(i.source_name.clone()).or_default();
            c.0 += usize::from(!i.read);
            c.1 += 1;
        }
        let names = |kind: SourceKind| {
            let mut v: Vec<String> = items
                .iter()
                .filter(|i| i.kind == kind)
                .map(|i| i.source_name.clone())
                .collect();
            v.sort();
            v.dedup();
            v
        };
        Reload {
            newest_id: items.iter().map(|i| i.id).max(),
            sources: Ok((names(SourceKind::Rss), names(SourceKind::Brew))),
            counts: Ok(counts),
            items: Ok(items),
        }
    }

    fn reloaded(items: Vec<Item>) -> App {
        let mut app = App::new(true, ThemeMode::Dark);
        app.apply_reload(reload_of(items));
        app
    }

    fn select_sidebar(app: &mut App, source: &str) {
        let i = app
            .sidebar_entries
            .iter()
            .position(
                |e| matches!(e, SidebarEntry::Source(n) | SidebarEntry::Builtin(n) if n == source),
            )
            .unwrap();
        app.sources_state.select(Some(i));
    }

    #[test]
    fn a_reload_part_that_fails_keeps_the_current_value_and_says_why() {
        let mut app = reloaded(vec![item(1, "A", "one", false)]);
        let mut failed = reload_of(vec![]);
        failed.items = Err("Could not load items: disk I/O error".into());
        app.apply_reload(failed);
        assert_eq!(app.items.len(), 1, "the items already shown were dropped");
        assert_eq!(
            app.status_message.as_deref(),
            Some("Could not load items: disk I/O error")
        );
    }

    #[test]
    fn set_read_moves_the_source_unread_count_once() {
        let mut app = reloaded(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
        app.set_read(1, true);
        assert_eq!(app.source_counts["A"], (1, 2));
        app.set_read(1, true);
        assert_eq!(
            app.source_counts["A"],
            (1, 2),
            "marking read twice counted twice"
        );
        app.set_read(1, false);
        assert_eq!(app.source_counts["A"], (2, 2));
    }

    #[test]
    fn hiding_the_filtered_source_drops_the_filter() {
        let mut app = reloaded(vec![item(1, "A", "one", false), item(2, "B", "two", false)]);
        app.source_filter = Some("A".into());
        app.toggle_hidden("B");
        assert_eq!(
            app.source_filter.as_deref(),
            Some("A"),
            "hiding another source"
        );
        app.toggle_hidden("A");
        assert_eq!(app.source_filter, None);
    }

    #[test]
    fn filtering_on_a_hidden_source_shows_it_again() {
        let mut app = reloaded(vec![item(1, "A", "one", false), item(2, "B", "two", false)]);
        app.toggle_hidden("A");
        select_sidebar(&mut app, "A");
        assert!(app.filter_on_selected_source());
        assert!(!app.hidden_sources.contains("A"));
        assert_eq!(app.source_filter.as_deref(), Some("A"));
        assert_eq!(app.focus, Focus::Items);
        assert_eq!(app.filtered_items().len(), 1);
    }

    #[test]
    fn filtering_on_a_section_header_changes_nothing() {
        let mut app = reloaded(vec![item(1, "A", "one", false)]);
        app.focus = Focus::Sources;
        app.sources_state.select(Some(1)); // "─ Feeds"
        assert!(matches!(app.sidebar_entries[1], SidebarEntry::Header(_)));
        assert!(!app.filter_on_selected_source());
        assert_eq!(app.focus, Focus::Sources);
        assert_eq!(app.source_filter, None);
    }

    #[test]
    fn a_reload_that_empties_the_list_leaves_no_item_selected() {
        let mut app = reloaded(vec![item(1, "A", "one", false)]);
        assert_eq!(app.items_state.selected(), Some(0));
        app.apply_reload(reload_of(vec![]));
        assert_eq!(app.items_state.selected(), None);
        app.apply_reload(reload_of(vec![item(2, "A", "two", false)]));
        assert_eq!(app.items_state.selected(), Some(0));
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
        app.apply_highlights(None); // last_seen_id is None: first load
        assert!(
            app.highlight_sources.is_empty(),
            "first load must not highlight any source"
        );
    }

    #[test]
    fn apply_highlights_detects_genuinely_new_items() {
        // After the first load, a subsequent reload with more items should
        // highlight only the sources that gained items.
        let mut app = app_with_items(vec![item(1, "A", "old", false), item(2, "B", "old", false)]);
        app.apply_highlights(None); // first load: ids up to 2 seen

        // Simulate DB returning one new item for A, none for B
        app.items.push(item(3, "A", "new", false));
        app.apply_highlights(None);

        assert!(app.highlight_sources.contains_key("A"), "A gained an item");
        assert!(
            !app.highlight_sources.contains_key("B"),
            "B did not gain items"
        );
    }

    #[test]
    fn apply_highlights_ignores_sources_with_unchanged_count() {
        let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
        app.apply_highlights(None); // first load
        app.apply_highlights(None); // same items: nothing new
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
        assert_eq!(ThemeMode::from_name("dark"), Some(ThemeMode::Dark));
        assert_eq!(ThemeMode::from_name("light"), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::from_name("90s"), Some(ThemeMode::Nineties));
        assert_eq!(ThemeMode::from_name("neon"), Some(ThemeMode::Neon));
        assert_eq!(ThemeMode::from_name("unknown"), None);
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

    // ── DbPoll closes the add-feed modal ─────────────────────────────────────
    // Through close_if_confirmed, which run_loop calls on every DbPoll.

    #[test]
    fn add_feed_modal_closes_on_db_poll_after_successful_add() {
        // Regression: the modal must close by itself once the feed is added and the
        // next DbPoll arrives, rather than requiring an extra keypress.
        let mut state = AddFeedState::open();
        state.status = Some("\"My Feed\" added".to_string());
        state.close_if_confirmed();
        assert!(!state.active, "modal must be closed after DbPoll");
        assert!(state.status.is_none(), "status must be cleared");
        assert!(state.url.is_empty());
    }

    #[test]
    fn add_feed_modal_not_closed_by_db_poll_when_mid_input() {
        // A DbPoll that arrives while the user is still typing (no status yet) must
        // keep the modal and what was typed.
        let mut state = AddFeedState::open();
        state.url = "https://example.com/rss".to_string();
        state.close_if_confirmed();
        assert!(state.active, "modal must stay open during mid-input DbPoll");
        assert_eq!(state.url, "https://example.com/rss");
    }

    // ── theme contrast ───────────────────────────────────────────────────────

    /// WCAG relative luminance; `None` for a color the terminal's own palette decides.
    fn luminance(c: Color) -> Option<f64> {
        let Color::Rgb(r, g, b) = c else { return None };
        let lin = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        Some(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b))
    }

    fn contrast(a: Color, b: Color) -> f64 {
        let (a, b) = (luminance(a).unwrap(), luminance(b).unwrap());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    // Regression: themes left the background, and some text colors, to the terminal,
    // so the same theme was readable on one terminal and not on another: white on
    // yellow in 90s on a dark terminal, light gray on white in light.
    #[test]
    fn every_theme_sets_its_own_colors_with_readable_contrast() {
        for theme in ThemeMode::ALL {
            let p = Palette::from(theme);
            let all = p.colors();
            assert!(
                all.iter().all(|c| luminance(*c).is_some()),
                "{theme:?}: a color is left to the terminal's palette"
            );
            // neon keeps its original accents, below these ratios, by choice.
            if theme == ThemeMode::Neon {
                continue;
            }
            // Text: WCAG AA, 4.5:1.
            for (name, fg, bg) in [
                ("text", p.fg, p.bg),
                ("read", p.read_fg, p.bg),
                ("source", p.source_fg, p.bg),
                ("date", p.date_fg, p.bg),
                ("url", p.url_fg, p.bg),
                ("section", p.section_fg, p.bg),
                ("brew", p.brew_fg, p.bg),
                ("selection", p.highlight_fg, p.highlight_bg),
                ("status bar", p.status_fg, p.status_bg),
            ] {
                let c = contrast(fg, bg);
                assert!(c >= 4.5, "{theme:?}: {name} contrast {c:.2} < 4.5");
            }
            // Indicators and borders: 3:1.
            for (name, fg) in [
                ("unread dot", p.unread_dot),
                ("focused border", p.focused_border),
            ] {
                let c = contrast(fg, p.bg);
                assert!(c >= 3.0, "{theme:?}: {name} contrast {c:.2} < 3");
            }
        }
    }

    // Regression: every theme color became 24-bit RGB, which terminals without
    // true color (Terminal.app before macOS 26, tmux without RGB, Linux consoles)
    // misread. There, each color goes to the nearest of the 256 xterm colors.
    #[test]
    fn without_true_color_every_theme_uses_the_256_color_palette() {
        for theme in ThemeMode::ALL {
            let p = Palette::for_terminal(theme, false);
            let all = p.colors();
            assert!(
                all.iter().all(|c| matches!(c, Color::Indexed(_))),
                "{theme:?}: {all:?}"
            );
        }
        assert_eq!(nearest_256(Color::Rgb(0, 0, 0)), Color::Indexed(16));
        assert_eq!(nearest_256(Color::Rgb(255, 255, 255)), Color::Indexed(231));
        assert_eq!(nearest_256(Color::Rgb(28, 28, 28)), Color::Indexed(234));
        assert_eq!(nearest_256(Color::Rgb(255, 96, 144)), Color::Indexed(204));
        assert_eq!(
            Palette::for_terminal(ThemeMode::Neon, true).bg,
            Palette::neon().bg
        );
    }
}
