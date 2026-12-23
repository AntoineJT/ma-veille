// SPDX-License-Identifier: GPL-3.0-or-later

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
// Through append_feed_to, the function append_feed writes with: a test that wrote
// its own copy of the entry would pass whatever append_feed does.

fn appended(initial: &str, feeds: &[(&str, &str)]) -> Config {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, initial).unwrap();
    for (name, url) in feeds {
        append_feed_to(&path, name, url).unwrap();
    }
    toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

#[test]
fn append_feed_produces_valid_toml() {
    let config = appended(
        "",
        &[("This Week in Rust", "https://this-week-in-rust.org/rss.xml")],
    );
    assert_eq!(config.feeds.len(), 1);
    assert_eq!(config.feeds[0].name, "This Week in Rust");
    assert_eq!(config.feeds[0].url, "https://this-week-in-rust.org/rss.xml");
    assert!(config.feeds[0].enabled);
}

#[test]
fn append_feed_escapes_special_chars() {
    // Names or URLs with quotes or backslashes must not break TOML
    let name = r#"Feed "with" quotes \ and a backslash"#;
    let url = r#"https://example.com/rss?q="x""#;
    let config = appended("[app]\n", &[(name, url)]);
    assert_eq!(config.feeds[0].name, name);
    assert_eq!(config.feeds[0].url, url);
}

#[test]
fn append_feed_can_append_multiple_feeds() {
    let config = appended(
        "[app]\n",
        &[
            ("Feed A", "https://a.com/rss"),
            ("Feed B", "https://b.com/rss"),
        ],
    );
    assert_eq!(config.feeds.len(), 2);
    assert_eq!(config.feeds[0].name, "Feed A");
    assert_eq!(config.feeds[1].name, "Feed B");
}

#[test]
fn append_feed_creates_a_missing_file_and_its_directory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ma-veille/config.toml");
    append_feed_to(&path, "A", "https://a.com/rss").unwrap();
    let config: Config = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(config.feeds.len(), 1);
}
