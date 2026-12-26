// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::Deserialize;
use std::path::PathBuf;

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
    Unreadable(std::io::Error),
    #[error("config.toml has a mistake, start ma-veille to see where")]
    Mistake(toml::de::Error),
}

impl Config {
    pub fn load() -> Result<Self, ConfigError> {
        let path = config_path().ok_or(ConfigError::NoFolder)?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&path).map_err(ConfigError::Unreadable)?;
        toml::from_str(&content).map_err(ConfigError::Mistake)
    }

    pub fn enabled_feeds(&self) -> Vec<FeedConfig> {
        self.feeds.iter().filter(|f| f.enabled).cloned().collect()
    }
}

pub fn config_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "ma-veille").map(|dirs| dirs.config_dir().join("config.toml"))
}

/// Append a new [[feeds]] entry to the config file.
pub fn append_feed(name: &str, url: &str) -> Result<()> {
    let path = config_path().context("Could not determine config directory")?;
    append_feed_to(&path, name, url)
}

/// Append a new [[feeds]] entry to the config file at `path`, creating it if needed.
fn append_feed_to(path: &std::path::Path, name: &str, url: &str) -> Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let entry = format!(
        "\n[[feeds]]\nname    = \"{}\"\nurl     = \"{}\"\nenabled = true\n",
        name.replace('\\', "\\\\").replace('"', "\\\""),
        url.replace('\\', "\\\\").replace('"', "\\\""),
    );
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(entry.as_bytes())?;
    Ok(())
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
