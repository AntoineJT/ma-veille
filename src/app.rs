use ratatui::style::Color;
use ratatui::widgets::{ListState, TableState};

use crate::models::Item;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        }
    }
}

impl From<&str> for ThemeMode {
    fn from(s: &str) -> Self {
        match s {
            "light" => ThemeMode::Light,
            _ => ThemeMode::Dark,
        }
    }
}

pub struct Palette {
    pub unread_dot:     Color,
    pub read_fg:        Color,
    pub source_fg:      Color,
    pub date_fg:        Color,
    pub focused_border: Color,
    pub url_fg:         Color,
    pub highlight_bg:   Color,
    pub status_bg:      Color,
    pub status_fg:      Color,
    pub section_fg:     Color,
    pub brew_fg:        Color,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            unread_dot:     Color::Cyan,
            read_fg:        Color::DarkGray,
            source_fg:      Color::Gray,
            date_fg:        Color::DarkGray,
            focused_border: Color::Cyan,
            url_fg:         Color::Blue,
            highlight_bg:   Color::DarkGray,
            status_bg:      Color::DarkGray,
            status_fg:      Color::White,
            section_fg:     Color::DarkGray,
            brew_fg:        Color::Green,
        }
    }

    pub fn light() -> Self {
        Self {
            unread_dot:     Color::Blue,
            read_fg:        Color::Gray,
            source_fg:      Color::DarkGray,
            date_fg:        Color::Gray,
            focused_border: Color::Blue,
            url_fg:         Color::Blue,
            highlight_bg:   Color::LightBlue,
            status_bg:      Color::Blue,
            status_fg:      Color::White,
            section_fg:     Color::DarkGray,
            brew_fg:        Color::Green,
        }
    }
}

impl From<ThemeMode> for Palette {
    fn from(theme: ThemeMode) -> Self {
        match theme {
            ThemeMode::Dark => Palette::dark(),
            ThemeMode::Light => Palette::light(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum SidebarEntry {
    All,
    Header(String),
    Source(String),   // RSS feed source
    Builtin(String),  // non-RSS built-in source (Homebrew, etc.)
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
    pub filter_text: String,
    pub filtering: bool,
    pub focus: Focus,
    pub sources_state: ListState,
    pub items_state: TableState,
    pub detail_scroll: u16,
    pub theme: ThemeMode,
    pub palette: Palette,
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
        }
    }

    pub fn filtered_items(&self) -> Vec<&Item> {
        self.items
            .iter()
            .filter(|item| {
                if let Some(src) = &self.source_filter {
                    if &item.source_name != src {
                        return false;
                    }
                }
                if !self.filter_text.is_empty()
                    && !item.title.to_lowercase().contains(&self.filter_text.to_lowercase())
                {
                    return false;
                }
                true
            })
            .collect()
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
        let mut i = match self.sources_state.selected() {
            Some(i) => (i + 1).min(len - 1),
            None => 0,
        };
        if matches!(self.sidebar_entries.get(i), Some(SidebarEntry::Header(_))) {
            i = (i + 1).min(len - 1);
        }
        self.sources_state.select(Some(i));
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
