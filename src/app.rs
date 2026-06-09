use ratatui::widgets::{ListState, TableState};

use crate::models::Item;

#[derive(Debug, Clone, PartialEq)]
pub enum Focus {
    Sources,
    Items,
    Detail,
}

pub struct App {
    pub items: Vec<Item>,
    pub sources: Vec<String>,
    pub source_filter: Option<String>,
    pub show_read: bool,
    pub filter_text: String,
    pub filtering: bool,
    pub focus: Focus,
    pub sources_state: ListState,
    pub items_state: TableState,
    pub detail_scroll: u16,
    pub quit: bool,
}

impl App {
    pub fn new(show_read: bool) -> Self {
        let mut sources_state = ListState::default();
        sources_state.select(Some(0));
        let mut items_state = TableState::default();
        items_state.select(Some(0));
        Self {
            items: vec![],
            sources: vec![],
            source_filter: None,
            show_read,
            filter_text: String::new(),
            filtering: false,
            focus: Focus::Items,
            sources_state,
            items_state,
            detail_scroll: 0,
            quit: false,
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
        let len = self.sources.len() + 2; // "All" + "Unread" + each source
        let i = match self.sources_state.selected() {
            Some(i) => (i + 1).min(len - 1),
            None => 0,
        };
        self.sources_state.select(Some(i));
    }

    pub fn prev_source(&mut self) {
        let i = match self.sources_state.selected() {
            Some(0) | None => 0,
            Some(i) => i - 1,
        };
        self.sources_state.select(Some(i));
    }
}
