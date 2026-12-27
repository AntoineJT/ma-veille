// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use chrono::{DateTime, FixedOffset, Local, Utc};
use url::{Position, Url};

use crate::text;
use ma_veille_core::config::FeedConfig;
use ma_veille_core::db::Db;
use ma_veille_core::look::{Background, Look, ThemeMode};
use ma_veille_core::models::{BREW_SOURCE, Item, SourceKind};

/// How long a sidebar source stays highlighted after receiving new items (ms).
const HIGHLIGHT_DURATION_MS: u128 = 1500;
/// How long the status bar confirms a key press before it lists the keys again.
const CONFIRMATION_DURATION_MS: u128 = 2000;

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

/// Titles are stored as the feeds write them, in HTML. A post may have none.
fn show_as_text(item: &mut Item) {
    let title = match &item.title {
        Some(title) => text::title_text(title),
        None => item.summary.as_deref().and_then(text::start_of),
    };
    if title.is_some() {
        item.title = title;
    }
}

/// The title of an item, as the list and the Detail panel show it.
pub fn shown_title(item: &Item) -> &str {
    item.title.as_deref().unwrap_or("(no title)")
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

pub struct App {
    pub items: Vec<Item>,
    pub sidebar_entries: Vec<SidebarEntry>,
    pub source_filter: Option<String>,
    pub show_read: bool,
    pub relative_dates: bool,
    /// The time relative dates count from; `None`, the clock. Fixed by the README
    /// screenshots, so they read "2h ago" whatever the day they are drawn, and show
    /// UTC whatever the machine.
    pub fixed_now: Option<DateTime<Utc>>,
    pub filter_text: String,
    pub filtering: bool,
    pub focus: Focus,
    /// The selected row of the Sources panel, section headers counted.
    pub source_row: usize,
    /// The selected row of the filtered item list.
    pub item_row: usize,
    pub detail_scroll: u16,
    pub look: Look,
    /// The themes drawn on the terminal's background, unless the user chose otherwise.
    pub terminal_background: Vec<ThemeMode>,
    /// Sources that recently received new items → highlighted in sidebar for 1.5s
    pub highlight_sources: HashMap<String, Instant>,
    /// Highest item id loaded so far; `None` until the first load. Ids only grow, so an
    /// item above it is new, whatever the read filter or the counts did meanwhile.
    pub last_seen_id: Option<i64>,
    /// Per source: (unread, total) over the whole database, for the sidebar
    pub source_counts: HashMap<String, (usize, usize)>,
    /// Sources excluded from the items list (session-only, highlight still applies)
    pub hidden_sources: HashSet<String>,
    /// The feeds of config.toml by name, paused ones included (see `set_feeds`). RSS
    /// sources outside it are not shown (their items stay in the DB). `None` shows every
    /// source, as before the config is read.
    pub configured_feeds: Option<Vec<FeedConfig>>,
    pub show_help: bool,
    /// One-off explanation shown in the status bar until the next key press
    pub status_message: Option<String>,
    /// Why the last reload lacks something
    pub reload_error: Option<String>,
    /// What the last key press did and when, shown in the status bar for a moment, unlike
    /// a `status_message`, which must be read
    pub confirmation: Option<(String, Instant)>,
    /// First visible line of the help overlay, when it is taller than the terminal
    pub help_scroll: u16,
    pub add_feed: AddFeedState,
    pub feeds_window: Option<FeedsWindow>,
}

/// The window that lists the feeds of config.toml.
#[derive(Default)]
pub struct FeedsWindow {
    /// The selected row.
    pub row: usize,
    pub removal: Option<FeedRemoval>,
}

/// The removal the user is asked to confirm. It holds the feed itself: the list under it
/// follows config.toml, and may move meanwhile.
pub struct FeedRemoval {
    pub feed: FeedConfig,
    /// How many items can be deleted with it.
    pub items: usize,
    pub delete_items: bool,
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

fn has_feed(feeds: &[FeedConfig], name: &str) -> bool {
    feeds.iter().any(|feed| feed.name == name)
}

/// The web address in `text`, if it is one, read as the daemon does to fetch it.
pub fn web_address(text: &str) -> Option<Url> {
    let url = Url::parse(text).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

/// Why a feed cannot have `text` as its address.
fn address_error(text: &str) -> Option<&'static str> {
    if text.is_empty() {
        return Some("URL is required");
    }
    match web_address(text) {
        Some(_) => None,
        None => Some("Not a web address, like https://example.com/rss"),
    }
}

/// The address of a feed as shown on screen: without its parameters nor its login, which can
/// be secret.
pub fn shown_address(text: &str) -> String {
    let Some(url) = web_address(text) else {
        return "not a web address".to_string();
    };
    let scheme = if url.scheme() == "https" {
        ""
    } else {
        "http://"
    };
    let has_login = !url[Position::BeforeUsername..Position::BeforeHost].is_empty();
    let login = if has_login { "…@" } else { "" };
    let address = &url[Position::BeforeHost..Position::AfterPath];
    let has_more = !url[Position::AfterPath..].is_empty();
    let more = if has_more { "?…" } else { "" };
    format!("{scheme}{login}{address}{more}")
}

/// The domain of the address in `text`, or nothing when it is not one.
fn suggest_name(text: &str) -> String {
    let url = web_address(text);
    let domain = url.as_ref().and_then(Url::host_str);
    domain.unwrap_or_default().to_string()
}

impl App {
    pub fn new(show_read: bool, theme: ThemeMode) -> Self {
        Self {
            items: vec![],
            sidebar_entries: vec![SidebarEntry::All],
            source_filter: None,
            show_read,
            filter_text: String::new(),
            filtering: false,
            focus: Focus::Items,
            source_row: 0,
            item_row: 0,
            detail_scroll: 0,
            look: Look {
                theme,
                backgrounds: BTreeMap::new(),
            },
            terminal_background: Vec::new(),
            relative_dates: true,
            fixed_now: None,
            highlight_sources: HashMap::new(),
            last_seen_id: None,
            source_counts: HashMap::new(),
            hidden_sources: HashSet::new(),
            configured_feeds: None,
            show_help: false,
            status_message: None,
            reload_error: None,
            confirmation: None,
            help_scroll: 0,
            add_feed: AddFeedState::default(),
            feeds_window: None,
        }
    }

    /// Whether the current theme is drawn on the terminal's background.
    pub fn uses_terminal_background(&self) -> bool {
        match self.look.backgrounds.get(&self.look.theme) {
            Some(chosen) => *chosen == Background::Terminal,
            None => self.terminal_background.contains(&self.look.theme),
        }
    }

    /// Draws the current theme on the terminal's background, or on its own again. Any
    /// theme: the user sees the result, and the same key undoes it.
    pub fn toggle_terminal_background(&mut self) {
        let (chosen, shown) = if self.uses_terminal_background() {
            (Background::Own, "its own")
        } else {
            (Background::Terminal, "your terminal's")
        };
        self.look.backgrounds.insert(self.look.theme, chosen);
        self.confirm(format!("{}: on {shown} background", self.look.theme.name()));
    }

    pub fn feeds(&self) -> &[FeedConfig] {
        self.configured_feeds.as_deref().unwrap_or_default()
    }

    /// Takes in the feeds of config.toml. The Feeds window stays on the same feed or, once
    /// it is removed, on the same row.
    pub fn set_feeds(&mut self, mut feeds: Vec<FeedConfig>) {
        feeds.sort_by(|a, b| a.name.cmp(&b.name)); // as in the sidebar
        let selected = self.selected_feed().cloned();
        if let Some(window) = &mut self.feeds_window {
            window.row = window.row.min(feeds.len().saturating_sub(1));
        }
        self.configured_feeds = Some(feeds);
        if let Some(feed) = selected {
            self.select_feed(&feed.name, &feed.url);
        }
    }

    /// Selects a feed in the Feeds window, when it is open and has that feed.
    pub fn select_feed(&mut self, name: &str, url: &str) {
        let index = self
            .feeds()
            .iter()
            .position(|feed| feed.name == name && feed.url == url);
        if let (Some(window), Some(index)) = (&mut self.feeds_window, index) {
            window.row = index;
        }
    }

    pub fn open_feeds_window(&mut self) {
        self.feeds_window = Some(FeedsWindow::default());
    }

    pub fn next_feed(&mut self) {
        let last = self.feeds().len().saturating_sub(1);
        if let Some(window) = &mut self.feeds_window {
            window.row = (window.row + 1).min(last);
        }
    }

    pub fn prev_feed(&mut self) {
        if let Some(window) = &mut self.feeds_window {
            window.row = window.row.saturating_sub(1);
        }
    }

    /// The feed the Feeds window is on; `None` when it is closed or empty.
    pub fn selected_feed(&self) -> Option<&FeedConfig> {
        self.feeds().get(self.feeds_window.as_ref()?.row)
    }

    /// Asks to confirm the removal of the selected feed.
    pub fn ask_feed_removal(&mut self) {
        let Some(feed) = self.selected_feed().cloned() else {
            return;
        };
        // Items are stored by name: those of a name used twice, in a file written by hand,
        // may be the other feed's, and are not offered for deletion.
        let shared = self.feeds().iter().filter(|f| f.name == feed.name).count() > 1;
        let items = match self.source_counts.get(&feed.name) {
            Some((_, total)) if !shared => *total,
            _ => 0,
        };
        if let Some(window) = &mut self.feeds_window {
            window.removal = Some(FeedRemoval {
                feed,
                items,
                delete_items: false,
            });
        }
    }

    /// Closes the Feeds window on the items of the selected feed, whatever their titles.
    /// Without any, it stays open and says so, rather than show an empty list.
    pub fn show_selected_feed(&mut self) {
        let Some(name) = self.selected_feed().map(|feed| feed.name.clone()) else {
            return;
        };
        if self.source_counts.contains_key(&name) {
            self.feeds_window = None;
            self.filter_text.clear();
            self.filter_on(Some(name.clone()));
            if self.filtered().next().is_none() {
                self.status_message = Some(format!("{name}: everything is read, [u] shows it"));
            }
        } else {
            self.status_message = Some(format!("{name} has no items yet"));
        }
    }

    /// Shows `message` in the status bar for a moment.
    pub fn confirm(&mut self, message: String) {
        self.confirmation = Some((message, Instant::now()));
    }

    /// Takes Enter in the Add Feed modal: goes on to the name, or returns the name and
    /// the address to save. What cannot be saved is explained in the modal, on its field.
    pub fn submit_new_feed(&mut self) -> Option<(String, String)> {
        let url = self.add_feed.url.trim().to_string();
        if let Some(error) = address_error(&url) {
            self.add_feed.error = Some(error.to_string());
            self.add_feed.field = AddFeedField::Url;
            return None;
        }
        if self.add_feed.field == AddFeedField::Url {
            self.add_feed.switch_field();
            return None;
        }
        let name = match self.add_feed.name.trim() {
            "" => suggest_name(&url),
            name => name.to_string(),
        };
        // Items are stored under their source's name: two sources would be mixed up.
        if name == BREW_SOURCE {
            self.add_feed.error = Some(format!("{name} is built in: choose another name"));
            return None;
        }
        if has_feed(self.feeds(), &name) {
            self.add_feed.error = Some("You already have a feed with this name".to_string());
            return None;
        }
        Some((name, url))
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
                && (needle.is_empty() || shown_title(item).to_lowercase().contains(&needle))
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

    /// The time relative dates count from.
    pub fn now(&self) -> DateTime<Utc> {
        #[expect(
            clippy::disallowed_methods,
            reason = "the one place that reads the clock"
        )]
        self.fixed_now.unwrap_or_else(Utc::now)
    }

    /// `date` in the user's time zone.
    pub fn local(&self, date: DateTime<Utc>) -> DateTime<FixedOffset> {
        match self.fixed_now {
            Some(_) => date.fixed_offset(),
            None => date.with_timezone(&Local).fixed_offset(),
        }
    }

    /// Hides or shows `source`. Hiding the source the list is filtered on drops the
    /// filter, which would otherwise show an empty list.
    pub fn toggle_hidden(&mut self, source: &str) {
        let selected = self.selected_id();
        if self.hidden_sources.contains(source) {
            self.hidden_sources.remove(source);
        } else {
            self.hidden_sources.insert(source.to_string());
            if self.source_filter.as_deref() == Some(source) {
                self.source_filter = None;
            }
        }
        self.select_again(selected);
    }

    /// The source of the selected sidebar entry; `None` on All or a section header.
    pub fn selected_sidebar_source(&self) -> Option<&str> {
        match self.sidebar_entries.get(self.source_row)? {
            SidebarEntry::Source(name) | SidebarEntry::Builtin(name) => Some(name),
            SidebarEntry::All | SidebarEntry::Header(_) => None,
        }
    }

    /// Filters the item list on the selected sidebar entry (All clears the filter) and
    /// moves to the list's top. Returns false, changing nothing, on a section header.
    pub fn filter_on_selected_source(&mut self) -> bool {
        let source = match self.sidebar_entries.get(self.source_row) {
            Some(SidebarEntry::All) => None,
            Some(SidebarEntry::Source(name) | SidebarEntry::Builtin(name)) => Some(name.clone()),
            Some(SidebarEntry::Header(_)) | None => return false,
        };
        self.filter_on(source);
        true
    }

    /// Filters the item list on `source`, or on none, and moves to the list's top.
    fn filter_on(&mut self, source: Option<String>) {
        // Selecting a hidden source means wanting to see it.
        if let Some(name) = &source {
            self.hidden_sources.remove(name);
        }
        self.source_filter = source;
        self.focus = Focus::Items;
        self.jump_top();
        self.clamp_item_selection();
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

    pub fn is_highlighted(&self, source: &str) -> bool {
        self.highlight_sources
            .get(source)
            .is_some_and(|since| since.elapsed().as_millis() < HIGHLIGHT_DURATION_MS)
    }

    fn shown_confirmation(&self) -> Option<&String> {
        self.confirmation
            .as_ref()
            .filter(|(_, shown)| shown.elapsed().as_millis() < CONFIRMATION_DURATION_MS)
            .map(|(message, _)| message)
    }

    /// Whether something on the screen goes away on its own in a moment.
    pub fn fades(&self) -> bool {
        self.shown_confirmation().is_some()
            || self
                .highlight_sources
                .keys()
                .any(|source| self.is_highlighted(source))
    }

    /// What the status bar says instead of listing the keys.
    pub fn message(&self) -> Option<&str> {
        self.status_message
            .as_ref()
            .or(self.shown_confirmation())
            .or(self.reload_error.as_ref())
            .map(String::as_str)
    }

    /// Takes in what a reload read from the database. A part that could not be read
    /// leaves the current value, and its error goes to the status bar until a reload works.
    pub fn apply_reload(&mut self, reload: Reload) {
        let selected = self.selected_id();
        self.reload_error = None;
        match reload.items {
            Ok(mut items) => {
                for item in items.iter_mut().filter(|i| i.kind == SourceKind::Rss) {
                    show_as_text(item);
                }
                self.items = items;
            }
            Err(e) => self.reload_error = Some(e),
        }
        match reload.counts {
            Ok(counts) => self.source_counts = counts,
            Err(e) => self.reload_error = Some(e),
        }
        // Highlight sources that gained new items (skipped on first load). Before hiding
        // removed feeds: a feed added back to the config brings old items, not new ones.
        self.apply_highlights(reload.newest_id);

        // Feeds removed from config.toml are not shown; their items stay in the DB.
        // Built-in sources (Homebrew) have no [[feeds]] entry and are always shown.
        if let Some(feeds) = &self.configured_feeds {
            self.items
                .retain(|i| i.kind != SourceKind::Rss || has_feed(feeds, &i.source_name));
        }
        self.highlight_sources
            .retain(|_, t| t.elapsed().as_millis() < HIGHLIGHT_DURATION_MS);
        match reload.sources {
            Ok((rss, builtins)) => self.apply_sources(rss, builtins),
            Err(e) => self.reload_error = Some(e),
        }
        self.select_again(selected);
    }

    fn apply_sources(&mut self, mut rss: Vec<String>, builtins: Vec<String>) {
        if let Some(feeds) = &self.configured_feeds {
            rss.retain(|name| has_feed(feeds, name));
            self.source_counts
                .retain(|name, _| has_feed(feeds, name) || builtins.contains(name));
        }
        // The list is rebuilt in alphabetical order, so a new source can shift the
        // selected one: keep the cursor on the same entry, not the same row.
        let selected = self.sidebar_entries.get(self.source_row).map(sidebar_key);
        self.sidebar_entries = build_sidebar_entries(&rss, &builtins);
        let mut keys = self.sidebar_entries.iter().map(sidebar_key);
        self.source_row = match keys.position(|key| Some(key) == selected) {
            Some(row) => row,
            // The selected source is gone: stay on the same row, within the list.
            None => self.source_row.min(self.sidebar_entries.len() - 1),
        };
        if matches!(
            self.sidebar_entries[self.source_row],
            SidebarEntry::Header(_)
        ) {
            self.prev_source();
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

    /// Changes the text the list is filtered on.
    pub fn edit_filter(&mut self, edit: impl FnOnce(&mut String)) {
        let selected = self.selected_id();
        edit(&mut self.filter_text);
        self.select_again(selected);
    }

    fn selected_id(&self) -> Option<i64> {
        self.selected_item().map(|item| item.id)
    }

    /// Selects the item that was before the list changed, or the one that took its place.
    fn select_again(&mut self, id: Option<i64>) {
        let row = self.filtered().position(|item| Some(item.id) == id);
        if let Some(row) = row {
            self.item_row = row;
        } else {
            self.clamp_item_selection();
            self.detail_scroll = 0;
        }
    }

    /// Keeps the item selection within the filtered list, once that list changed.
    fn clamp_item_selection(&mut self) {
        let last = self.filtered().count().saturating_sub(1);
        self.item_row = self.item_row.min(last);
    }

    pub fn selected_item(&self) -> Option<&Item> {
        self.filtered().nth(self.item_row)
    }

    pub fn next_item(&mut self) {
        self.item_row += 1;
        self.clamp_item_selection();
        self.detail_scroll = 0;
    }

    pub fn prev_item(&mut self) {
        self.item_row = self.item_row.saturating_sub(1);
        self.detail_scroll = 0;
    }

    pub fn jump_top(&mut self) {
        self.item_row = 0;
        self.detail_scroll = 0;
    }

    pub fn jump_bottom(&mut self) {
        self.item_row = self.filtered().count().saturating_sub(1);
        self.detail_scroll = 0;
    }

    pub fn next_source(&mut self) {
        // Past the section headers; below the last source, stay put.
        let is_source =
            |row: &usize| !matches!(self.sidebar_entries[*row], SidebarEntry::Header(_));
        let mut below = self.source_row + 1..self.sidebar_entries.len();
        if let Some(row) = below.find(is_source) {
            self.source_row = row;
        }
    }

    pub fn last_source(&mut self) {
        // The list never ends with a section header.
        self.source_row = self.sidebar_entries.len() - 1;
    }

    pub fn prev_source(&mut self) {
        self.source_row = self.source_row.saturating_sub(1);
        if matches!(
            self.sidebar_entries.get(self.source_row),
            Some(SidebarEntry::Header(_))
        ) {
            self.source_row = self.source_row.saturating_sub(1);
        }
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
