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

pub fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", "ma-veille")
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
}
