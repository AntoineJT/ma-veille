// SPDX-License-Identifier: GPL-3.0-or-later

use chrono::{DateTime, Utc};

#[derive(Debug, Clone, PartialEq)]
pub enum SourceKind {
    Rss,
    Brew,
}

impl SourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceKind::Rss => "rss",
            SourceKind::Brew => "brew",
        }
    }
}

impl std::str::FromStr for SourceKind {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "brew" => SourceKind::Brew,
            _ => SourceKind::Rss,
        })
    }
}

/// The source every Homebrew item is stored under.
pub const BREW_SOURCE: &str = "Homebrew";

#[derive(Debug, Clone)]
pub struct Item {
    pub id: i64,
    /// Dedup key: feed item id, or "brew:formula:NAME" / "brew:cask:NAME"
    pub guid: String,
    pub source_name: String,
    /// A post may have none, as on Mastodon.
    pub title: Option<String>,
    pub url: Option<String>,
    pub summary: Option<String>,
    pub published_at: Option<DateTime<Utc>>,
    pub fetched_at: DateTime<Utc>,
    pub read: bool,
    pub kind: SourceKind,
}

/// An item to store: the database numbers it, and it starts unread.
#[derive(Debug)]
pub struct NewItem {
    /// See [`Item::guid`].
    pub guid: String,
    /// The feed gives it no id, so its guid changes with its title: an item of the same source,
    /// link and publication date is this one.
    pub known_by_link: bool,
    pub source_name: String,
    pub title: Option<String>,
    pub url: Option<String>,
    pub summary: Option<String>,
    pub published_at: Option<DateTime<Utc>>,
    pub fetched_at: DateTime<Utc>,
    pub kind: SourceKind,
}

/// The guid of a Homebrew item: `brew:<formula|cask>:<name>`. Inserting and refreshing
/// items both rely on it, so it is written in one place.
pub fn brew_guid(subkind: &str, name: &str) -> String {
    format!("brew:{subkind}:{name}")
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod tests;
