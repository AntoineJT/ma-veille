// SPDX-License-Identifier: GPL-3.0-or-later

use directories::ProjectDirs;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs::Metadata;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tempfile::NamedTempFile;
use toml_edit::{ArrayOfTables, DocumentMut, Item, RawString, Table, TableLike, TomlError, Value};

use crate::look::{Background, Look, ThemeMode};

/// A missing key, or a missing section, takes its value from the `Default` impls
/// below, the one place each default is written.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub app: AppConfig,
    pub brew: BrewConfig,
    pub feeds: Vec<FeedConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub poll_interval_secs: u64,
    pub show_read: bool,
    pub theme: String,
    /// What the terminal's own background is, for the themes that suit it to use it.
    pub terminal_background: String,
    pub backgrounds: BTreeMap<ThemeMode, Background>,
}

/// The shortest poll interval the daemon accepts. Below it, a feed server sees a
/// request every few seconds — and 0 made the daemon fetch in a tight loop.
pub const MIN_POLL_INTERVAL_SECS: u64 = 60;

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            poll_interval_secs: 300,
            show_read: false,
            theme: "dark".to_string(),
            terminal_background: "auto".to_string(),
            backgrounds: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct BrewConfig {
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl Default for BrewConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FeedConfig {
    pub name: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Why there is no config. The daemon logs it, so toml's own error is not in the message: it
/// quotes the file, where the address of a private feed holds a token.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("no folder for config.toml")]
    NoFolder,
    #[error("cannot read config.toml: {0}")]
    Unreadable(io::Error),
    #[error("config.toml has a mistake, start ma-veille to see where")]
    Mistake(TomlError),
}

/// Why config.toml was not changed. Shown on the user's screen, never logged: it can quote
/// the file.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("config.toml cannot be read")]
    Unreadable(#[source] io::Error),
    #[error("config.toml has a mistake: {}", .0.message())]
    Mistake(#[from] TomlError),
    #[error("{0} is not a section in config.toml")]
    NotASection(&'static str),
    #[error("this feed is no longer in config.toml")]
    FeedGone,
    #[error("config.toml cannot be written")]
    Unwritable(#[source] io::Error),
}

/// The one place that reads the text of config.toml: a change is saved only if the programs
/// can read it.
impl FromStr for Config {
    type Err = TomlError;

    fn from_str(text: &str) -> Result<Self, TomlError> {
        Ok(toml_edit::de::from_str(text)?)
    }
}

impl Config {
    pub fn load() -> Result<Self, ConfigError> {
        let path = config_path().ok_or(ConfigError::NoFolder)?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&path).map_err(ConfigError::Unreadable)?;
        content.parse().map_err(ConfigError::Mistake)
    }

    pub fn enabled_feeds(&self) -> Vec<FeedConfig> {
        self.feeds.iter().filter(|f| f.enabled).cloned().collect()
    }
}

pub fn config_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "ma-veille").map(|dirs| dirs.config_dir().join("config.toml"))
}

/// Adds a feed to the config file at `path`, creating it if needed.
pub fn add_feed(path: &Path, name: &str, url: &str) -> Result<Config, SaveError> {
    edit(path, |doc| {
        let mut feed = Table::new();
        set(&mut feed, "name", name);
        set(&mut feed, "url", url);
        set(&mut feed, "enabled", true);
        match feeds(doc) {
            Item::ArrayOfTables(sections) => sections.push(feed),
            Item::Value(Value::Array(list)) => list.push(feed.into_inline_table()),
            _ => return Err(SaveError::NotASection("feeds")),
        }
        Ok(())
    })
}

/// The feeds of `doc`: `[[feeds]]` sections, or a list `feeds = [ … ]` if the user wrote one.
fn feeds(doc: &mut DocumentMut) -> &mut Item {
    doc.entry("feeds")
        .or_insert(Item::ArrayOfTables(ArrayOfTables::new()))
}

/// Writes in the config file at `path` what changed from the look `before` to the one `after`.
/// The rest of the file stays as it is, comments included.
pub fn save_look(path: &Path, before: &Look, after: &Look) -> Result<(), SaveError> {
    if before == after {
        return Ok(());
    }
    edit(path, |doc| {
        let app = section(doc.as_table_mut(), "app")?;
        if after.theme != before.theme {
            set(app, "theme", after.theme.name());
        }
        for (theme, background) in &after.backgrounds {
            if before.backgrounds.get(theme) != Some(background) {
                let backgrounds = section(app, "backgrounds")?;
                set(backgrounds, theme.name(), background.name());
            }
        }
        Ok(())
    })?;
    Ok(())
}

/// The section `name` of `parent`, added when missing.
fn section<'a>(
    parent: &'a mut dyn TableLike,
    name: &'static str,
) -> Result<&'a mut dyn TableLike, SaveError> {
    parent
        .entry(name)
        .or_insert(Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or(SaveError::NotASection(name))
}

/// Sets `key` to `new`, keeping the spaces and the comment around the value it had.
fn set(section: &mut dyn TableLike, key: &str, new: impl Into<Value>) {
    let mut new = new.into();
    if let Some(old) = section.get_mut(key).and_then(Item::as_value_mut) {
        *new.decor_mut() = old.decor().clone();
        *old = new;
    } else {
        section.insert(key, Item::Value(new));
    }
}

/// Removes `feed` from the config file at `path`, with the comment right above it. A
/// comment that a blank line sets apart stays: it may be about the feeds that follow, or
/// be a feed commented out.
pub fn remove_feed(path: &Path, feed: &FeedConfig) -> Result<Config, SaveError> {
    edit(path, |doc| {
        let feeds = feeds(doc);
        let Some(index) = position(feeds, feed) else {
            return Ok(()); // already removed, by hand for example
        };
        let removed = match feeds {
            Item::ArrayOfTables(sections) => sections.remove(index),
            list => {
                list.as_array_mut().map(|list| list.remove(index));
                return Ok(());
            }
        };
        let removed_above = text(removed.decor().prefix());
        // What comes before a table belongs to it: the kept comments go to the next one.
        let next = doc
            .iter_mut()
            .flat_map(|(_, item)| match item {
                Item::Table(table) => vec![table],
                Item::ArrayOfTables(tables) => tables.iter_mut().collect(),
                _ => Vec::new(),
            })
            .filter(|table| table.position() > removed.position())
            .min_by_key(|table| table.position());
        if let Some(next) = next {
            let above = keep_comments(removed_above, text(next.decor().prefix()));
            next.decor_mut().set_prefix(above);
        } else {
            let end = keep_comments(removed_above, text(Some(doc.trailing())));
            doc.set_trailing(end);
        }
        Ok(())
    })
}

fn text(raw: Option<&RawString>) -> &str {
    raw.and_then(RawString::as_str).unwrap_or_default()
}

/// What stays above a feed being removed, then what is `below` it. A blank line stays
/// below them: they would otherwise go with the next feed removed.
fn keep_comments(above: &str, below: &str) -> String {
    let is_blank = |line: &&str| line.trim().is_empty();
    // Without the last piece, when it is the feed's own indentation.
    let lines: Vec<&str> = above
        .split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .collect();
    let blank = lines.iter().rposition(is_blank).unwrap_or(0);
    let first_below = below.split_inclusive('\n').next();
    let end = if blank == 0 || first_below.is_some_and(|line| is_blank(&line)) {
        blank
    } else {
        blank + 1
    };
    lines[..end].concat() + below
}

/// Pauses `feed` in the config file at `path`, or resumes it.
pub fn set_feed_enabled(
    path: &Path,
    feed: &FeedConfig,
    enabled: bool,
) -> Result<Config, SaveError> {
    edit(path, |doc| {
        let feeds = feeds(doc);
        let table = position(feeds, feed)
            .and_then(|index| feeds.get_mut(index)?.as_table_like_mut())
            .ok_or(SaveError::FeedGone)?;
        set(table, "enabled", enabled);
        Ok(())
    })
}

/// Where `feed` is in `feeds`. By name and address: a file written by hand can hold the same
/// name twice.
fn position(feeds: &Item, feed: &FeedConfig) -> Option<usize> {
    let holds = |item: &Item, key, value| item.get(key).and_then(Item::as_str) == Some(value);
    (0..)
        .map_while(|index| feeds.get(index))
        .position(|item| holds(item, "name", &feed.name) && holds(item, "url", &feed.url))
}

/// Applies `change` to the config file at `path`, keeping its comments and layout, and
/// returns the config it then holds. A file with a mistake is left as it is.
fn edit(
    path: &Path,
    change: impl FnOnce(&mut DocumentMut) -> Result<(), SaveError>,
) -> Result<Config, SaveError> {
    let text = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        read => read.map_err(SaveError::Unreadable)?,
    };
    let mut doc: DocumentMut = text.parse()?;
    change(&mut doc)?;
    let text = doc.to_string();
    let config = text.parse()?;
    replace(path, text.trim_start_matches('\n')).map_err(SaveError::Unwritable)?;
    Ok(config)
}

/// Replaces the file at `path` in one step: a full disk must not leave it cut short. Its
/// owner alone can read the new one, as the address of a feed can hold a token.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    // Where a link leads, so that it stays one: dotfiles are often kept this way. Its file
    // may not exist yet.
    let path = path
        .canonicalize()
        .or_else(|_| path.read_link().map(|target| path.with_file_name(target)))
        .unwrap_or_else(|_| path.to_path_buf());
    // Its folder's permissions alone would let it be replaced.
    let read_only = |file: Metadata| file.permissions().readonly();
    if path.metadata().is_ok_and(read_only) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let folder = path.parent().ok_or(io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(folder)?;
    let mut new = NamedTempFile::new_in(folder)?;
    new.write_all(text.as_bytes())?;
    new.persist(path)?;
    Ok(())
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
