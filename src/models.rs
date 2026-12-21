// SPDX-License-Identifier: GPL-3.0-or-later

use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Default, PartialEq)]
pub enum SourceKind {
    #[default]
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

/// `Default` gives an unread RSS item with no id, url, summary or date, fetched at
/// the Unix epoch: a base for tests, which name only the fields that matter to them.
#[derive(Debug, Clone, Default)]
pub struct Item {
    pub id: i64,
    /// Dedup key: feed item id, or "brew:formula:NAME" / "brew:cask:NAME"
    pub guid: String,
    pub source_name: String,
    pub title: String,
    pub url: Option<String>,
    pub summary: Option<String>,
    pub published_at: Option<DateTime<Utc>>,
    pub fetched_at: DateTime<Utc>,
    pub read: bool,
    pub kind: SourceKind,
}

/// The guid of a Homebrew item: `brew:<formula|cask>:<name>`. Inserting and refreshing
/// items both rely on it, so it is written in one place.
pub fn brew_guid(subkind: &str, name: &str) -> String {
    format!("brew:{subkind}:{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_kind_roundtrip() {
        assert_eq!("brew".parse::<SourceKind>().unwrap(), SourceKind::Brew);
        assert_eq!("rss".parse::<SourceKind>().unwrap(), SourceKind::Rss);
        assert_eq!(SourceKind::Brew.as_str(), "brew");
        assert_eq!(SourceKind::Rss.as_str(), "rss");
    }

    #[test]
    fn source_kind_unknown_defaults_to_rss() {
        assert_eq!("anything".parse::<SourceKind>().unwrap(), SourceKind::Rss);
        assert_eq!("".parse::<SourceKind>().unwrap(), SourceKind::Rss);
    }
}
