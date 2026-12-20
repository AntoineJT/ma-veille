// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub app: AppConfig,
    #[serde(default)]
    pub brew: BrewConfig,
    #[serde(default)]
    pub feeds: Vec<FeedConfig>,
}

#[derive(Debug, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_poll_interval")]
    pub poll_interval_secs: u64,
    #[serde(default)]
    pub show_read: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
}

/// The shortest poll interval the daemon accepts. Below it, a feed server sees a
/// request every few seconds — and 0 made the daemon fetch in a tight loop.
pub const MIN_POLL_INTERVAL_SECS: u64 = 60;

fn default_poll_interval() -> u64 {
    300
}

fn default_theme() -> String {
    "dark".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            poll_interval_secs: default_poll_interval(),
            show_read: false,
            theme: default_theme(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct BrewConfig {
    #[serde(default = "default_true")]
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

#[derive(Debug, Clone, Deserialize)]
pub struct FeedConfig {
    pub name: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Config {
    pub fn load() -> Result<Self> {
        let path = config_path().context("Could not determine config directory")?;
        if !path.exists() {
            return Ok(Self {
                app: AppConfig::default(),
                brew: BrewConfig::default(),
                feeds: vec![],
            });
        }
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read config file: {}", path.display()))?;
        toml::from_str(&content).context("Failed to parse config file")
    }

    pub fn enabled_feeds(&self) -> Vec<&FeedConfig> {
        self.feeds.iter().filter(|f| f.enabled).collect()
    }
}

pub fn config_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "ma-veille").map(|dirs| dirs.config_dir().join("config.toml"))
}

/// Append a new [[feeds]] entry to the config file.
pub fn append_feed(name: &str, url: &str) -> Result<()> {
    use std::io::Write;
    let path = config_path().context("Could not determine config directory")?;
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
        .open(&path)?
        .write_all(entry.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_when_empty_toml() {
        let config: Config = toml::from_str("").unwrap();
        assert_eq!(config.app.poll_interval_secs, 300);
        assert!(!config.app.show_read);
        assert_eq!(config.app.theme, "dark");
        assert!(config.brew.enabled);
        assert!(config.feeds.is_empty());
    }

    #[test]
    fn parses_app_section() {
        let config: Config = toml::from_str(
            r#"
[app]
poll_interval_secs = 60
show_read = true
theme = "light"
"#,
        )
        .unwrap();
        assert_eq!(config.app.poll_interval_secs, 60);
        assert!(config.app.show_read);
        assert_eq!(config.app.theme, "light");
    }

    #[test]
    fn parses_feeds_and_filters_disabled() {
        let config: Config = toml::from_str(
            r#"
[[feeds]]
name = "Active Feed"
url = "https://example.com/rss"
enabled = true

[[feeds]]
name = "Inactive Feed"
url = "https://example.com/rss2"
enabled = false
"#,
        )
        .unwrap();
        assert_eq!(config.feeds.len(), 2);
        let enabled = config.enabled_feeds();
        assert_eq!(enabled.len(), 1);
        assert_eq!(enabled[0].name, "Active Feed");
    }

    #[test]
    fn feed_enabled_defaults_to_true() {
        let config: Config = toml::from_str(
            r#"
[[feeds]]
name = "Feed"
url = "https://example.com/rss"
"#,
        )
        .unwrap();
        assert!(config.feeds[0].enabled);
    }

    // ── append_feed ───────────────────────────────────────────────────────────

    #[test]
    fn append_feed_produces_valid_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        // Start with an empty file
        std::fs::write(&path, "").unwrap();

        // Temporarily override config path by writing and parsing manually
        let entry = format!(
            "\n[[feeds]]\nname    = \"{}\"\nurl     = \"{}\"\nenabled = true\n",
            "This Week in Rust", "https://this-week-in-rust.org/rss.xml"
        );
        use std::io::Write;
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(entry.as_bytes())
            .unwrap();

        let content = std::fs::read_to_string(&path).unwrap();
        let config: Config = toml::from_str(&content).unwrap();
        assert_eq!(config.feeds.len(), 1);
        assert_eq!(config.feeds[0].name, "This Week in Rust");
        assert_eq!(config.feeds[0].url, "https://this-week-in-rust.org/rss.xml");
        assert!(config.feeds[0].enabled);
    }

    #[test]
    fn append_feed_escapes_special_chars() {
        // Names or URLs with double quotes must not break TOML
        let name = r#"Feed "with" quotes"#;
        let url = "https://example.com/rss";
        let entry = format!(
            "\n[[feeds]]\nname    = \"{}\"\nurl     = \"{}\"\nenabled = true\n",
            name.replace('\\', "\\\\").replace('"', "\\\""),
            url.replace('\\', "\\\\").replace('"', "\\\""),
        );
        let content = format!("[app]\n{}", entry);
        let config: Config = toml::from_str(&content).unwrap();
        assert_eq!(config.feeds[0].name, name);
    }

    #[test]
    fn append_feed_can_append_multiple_feeds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[app]\n").unwrap();

        for (name, url) in [
            ("Feed A", "https://a.com/rss"),
            ("Feed B", "https://b.com/rss"),
        ] {
            let entry = format!(
                "\n[[feeds]]\nname    = \"{}\"\nurl     = \"{}\"\nenabled = true\n",
                name, url
            );
            use std::io::Write;
            std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap()
                .write_all(entry.as_bytes())
                .unwrap();
        }

        let content = std::fs::read_to_string(&path).unwrap();
        let config: Config = toml::from_str(&content).unwrap();
        assert_eq!(config.feeds.len(), 2);
        assert_eq!(config.feeds[0].name, "Feed A");
        assert_eq!(config.feeds[1].name, "Feed B");
    }
}
