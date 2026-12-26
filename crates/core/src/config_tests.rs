// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn defaults_when_empty_toml() {
    let config: Config = "".parse().unwrap();
    assert_eq!(config.app.poll_interval_secs, 300);
    assert!(!config.app.show_read);
    assert_eq!(config.app.theme, "dark");
    assert!(config.brew.enabled);
    assert!(config.feeds.is_empty());
}

#[test]
fn parses_app_section() {
    let config: Config = r#"
[app]
poll_interval_secs = 60
show_read = true
theme = "light"
"#
    .parse()
    .unwrap();
    assert_eq!(config.app.poll_interval_secs, 60);
    assert!(config.app.show_read);
    assert_eq!(config.app.theme, "light");
}

#[test]
fn parses_feeds_and_filters_disabled() {
    let config: Config = r#"
[[feeds]]
name = "Active Feed"
url = "https://example.com/rss"
enabled = true

[[feeds]]
name = "Inactive Feed"
url = "https://example.com/rss2"
enabled = false
"#
    .parse()
    .unwrap();
    assert_eq!(config.feeds.len(), 2);
    let enabled = config.enabled_feeds();
    assert_eq!(enabled.len(), 1);
    assert_eq!(enabled[0].name, "Active Feed");
}

#[test]
fn feed_enabled_defaults_to_true() {
    let config: Config = r#"
[[feeds]]
name = "Feed"
url = "https://example.com/rss"
"#
    .parse()
    .unwrap();
    assert!(config.feeds[0].enabled);
}

// ── editing the feeds ─────────────────────────────────────────────────────

/// The config file after `edit` changed one holding `initial`.
fn edited(initial: &str, edit: impl FnOnce(&Path) -> Result<Config, SaveError>) -> String {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, initial).unwrap();
    let returned = edit(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let saved: Config = text.parse().unwrap();
    assert_eq!(format!("{returned:?}"), format!("{saved:?}"));
    text
}

fn feed(name: &str) -> FeedConfig {
    FeedConfig {
        name: name.to_string(),
        url: format!("https://{name}.com/rss"),
        enabled: true,
    }
}

const COMMENTED: &str = r#"# My config

[app]
theme = "light" # easier on my eyes

# Read every morning
[[feeds]]
name = "a"
url = "https://a.com/rss"
enabled = true # for now

# [[feeds]]
# name = "later"

# Too noisy?
[[feeds]]
name = "b"
url = "https://b.com/rss"

# Homebrew
[brew]
enabled = false
"#;

#[test]
fn a_feed_is_added_after_the_others_and_the_rest_stays() {
    let text = edited(COMMENTED, |path| add_feed(path, "c", "https://c.com/rss"));
    let added = "\n[[feeds]]\nname = \"c\"\nurl = \"https://c.com/rss\"\nenabled = true\n";
    assert_eq!(
        text,
        COMMENTED.replace("\n# Homebrew", &format!("{added}\n# Homebrew"))
    );
}

#[test]
fn a_feed_can_be_added_whatever_the_file_holds() {
    for initial in [
        "",
        "[app]\n",
        "[app]\ntheme = \"dark\"",
        "feeds = []\n",
        "feeds = [{ name = \"a\", url = \"u\" }]\n",
        "# only a comment",
    ] {
        // Names or URLs with quotes or backslashes must not break TOML.
        let (name, url) = (r#"The "best" \ feed"#, r#"https://example.com/rss?q="x""#);
        let text = edited(initial, |path| add_feed(path, name, url));
        let config: Config = text.parse().unwrap();
        let added = config.feeds.last().unwrap();
        assert_eq!((added.name.as_str(), added.url.as_str()), (name, url));
        assert!(added.enabled, "{initial:?}");
    }
}

#[test]
fn adding_a_feed_creates_a_missing_file_and_its_directory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ma-veille/config.toml");
    let config = add_feed(&path, "a", "https://a.com/rss").unwrap();
    assert_eq!(config.feeds.len(), 1);
    assert!(path.exists());
}

#[test]
fn a_removed_feed_takes_only_the_comment_right_above_it() {
    let first = "# Read every morning\n[[feeds]]\nname = \"a\"\nurl = \"https://a.com/rss\"\nenabled = true # for now\n\n";
    let text = edited(COMMENTED, |path| remove_feed(path, &feed("a")));
    assert_eq!(text, COMMENTED.replace(first, ""));

    let second = "# Too noisy?\n[[feeds]]\nname = \"b\"\nurl = \"https://b.com/rss\"\n\n";
    let text = edited(COMMENTED, |path| remove_feed(path, &feed("b")));
    assert_eq!(text, COMMENTED.replace(second, ""));
}

// A file saved on Windows, or a blank line that holds spaces.
#[test]
fn a_comment_is_set_apart_by_any_blank_line() {
    let feed_a = "[[feeds]]\nname = \"a\"\nurl = \"https://a.com/rss\"\n";
    for above in [
        "# Later: C\r\n\r\n# Too noisy?\r\n",
        "# Later: C\n  \n# Too noisy?\n",
    ] {
        let text = edited(&format!("{above}{feed_a}"), |path| {
            remove_feed(path, &feed("a"))
        });
        assert_eq!(text.trim_end(), "# Later: C", "{above:?}");
    }
}

#[test]
fn comments_above_the_last_feed_go_to_the_end_of_the_file() {
    let initial = "# Mine\n\n[[feeds]]\nname = \"a\"\nurl = \"https://a.com/rss\"\n# The end\n";
    let text = edited(initial, |path| remove_feed(path, &feed("a")));
    assert_eq!(text, "# Mine\n\n# The end\n");
}

// The blank line stays with it: right above the next feed, it would leave with that one.
#[test]
fn a_comment_set_apart_outlives_several_removals() {
    let text = "# [[feeds]]\n# name = \"later\"\n\n[[feeds]]\nname = \"a\"\nurl = \"https://a.com/rss\"\n[[feeds]]\nname = \"b\"\nurl = \"https://b.com/rss\"\n[brew]\n";
    let text = edited(text, |path| remove_feed(path, &feed("a")));
    let text = edited(&text, |path| remove_feed(path, &feed("b")));
    assert_eq!(text, "# [[feeds]]\n# name = \"later\"\n\n[brew]\n");
}

#[test]
fn a_feed_is_removed_by_name_and_address() {
    let twice = "[[feeds]]\nname = \"a\"\nurl = \"other\"\n\n[[feeds]]\nname = \"a\"\nurl = \"https://a.com/rss\"\n";
    let text = edited(twice, |path| remove_feed(path, &feed("a")));
    assert_eq!(text, "[[feeds]]\nname = \"a\"\nurl = \"other\"\n");
}

#[test]
fn pausing_a_feed_changes_only_its_enabled_key() {
    let text = edited(COMMENTED, |path| set_feed_enabled(path, &feed("a"), false));
    let paused = COMMENTED.replace("enabled = true # for now", "enabled = false # for now");
    assert_eq!(text, paused);
    let text = edited(&paused, |path| set_feed_enabled(path, &feed("a"), true));
    assert_eq!(text, COMMENTED);

    let text = edited(COMMENTED, |path| set_feed_enabled(path, &feed("b"), false));
    let url = "url = \"https://b.com/rss\"\n";
    assert_eq!(
        text,
        COMMENTED.replace(url, &format!("{url}enabled = false\n"))
    );
}

#[test]
fn feeds_written_on_one_line_are_edited_too() {
    let initial = "feeds = [{ name = \"a\", url = \"https://a.com/rss\" }, { name = \"b\", url = \"https://b.com/rss\" }]\n";
    let text = edited(initial, |path| set_feed_enabled(path, &feed("b"), false));
    assert!(text.contains("enabled = false"), "{text}");
    let config: Config = text.parse().unwrap();
    assert_eq!(config.enabled_feeds().len(), 1);
    let text = edited(initial, |path| remove_feed(path, &feed("a")));
    assert_eq!(
        text,
        "[[feeds]]\nname = \"b\"\nurl = \"https://b.com/rss\"\n"
    );
}

#[test]
fn the_comments_of_feeds_written_as_a_list_stay() {
    let initial = r#"# My config

# My feeds
feeds = [
    # Every morning
    { name = "a", url = "https://a.com/rss" },
    # { name = "later", url = "https://later.com/rss" },
    { name = "b", url = "https://b.com/rss" }, # noisy
    # The end
]
"#;
    let text = edited(initial, |path| set_feed_enabled(path, &feed("b"), false));
    assert_eq!(
        text,
        r#"# My config

# My feeds

# Every morning
[[feeds]]
name = "a"
url = "https://a.com/rss"

# { name = "later", url = "https://later.com/rss" },
[[feeds]]
name = "b"
url = "https://b.com/rss"
enabled = false

# noisy
# The end
"#
    );
    // A blank line sets a comment apart from the feed below, which goes without it.
    let text = edited(
        initial
            .replace("},\n    { name = \"b\"", "},\n\n    { name = \"b\"")
            .as_str(),
        |path| remove_feed(path, &feed("b")),
    );
    assert!(text.contains("\n# { name = \"later\""), "{text}");
    let emptied = edited("# My feeds\nfeeds = [\n  # none yet\n]\n", |path| {
        add_feed(path, "a", "https://a.com/rss")
    });
    for comment in ["# My feeds\n", "# none yet\n"] {
        assert!(emptied.contains(comment), "{emptied}");
    }
}

#[test]
fn a_file_with_a_mistake_is_left_as_it_is() {
    for mistake in ["[app\n", "[app]\ntheme = 3\n", "feeds = \"none\"\n"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, mistake).unwrap();
        assert!(add_feed(&path, "a", "https://a.com/rss").is_err());
        assert!(remove_feed(&path, &feed("a")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), mistake);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

#[cfg(unix)]
#[test]
fn a_link_to_a_file_not_created_yet_stays_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("config.toml");
    std::os::unix::fs::symlink("dotfiles/ma-veille.toml", &link).unwrap();
    add_feed(&link, "a", "https://a.com/rss").unwrap();
    assert!(link.is_symlink());
    let real = std::fs::read_to_string(dir.path().join("dotfiles/ma-veille.toml")).unwrap();
    assert!(real.contains("a.com"));
}

/// A look with the backgrounds chosen for these themes.
fn look<const N: usize>(theme: ThemeMode, backgrounds: [(ThemeMode, Background); N]) -> Look {
    let backgrounds = backgrounds.into();
    Look { theme, backgrounds }
}

/// The config file `text` once the look went from dark, with no background chosen, to `after`.
fn with_look(text: &str, after: &Look) -> String {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, text).unwrap();
    save_look(&path, &look(ThemeMode::Dark, []), after).unwrap();
    std::fs::read_to_string(&path).unwrap()
}

#[test]
fn a_saved_look_keeps_the_comments_and_the_layout() {
    let text = "# Mine\n[app]\nshow_read = true\ntheme   = \"dark\"   # at night\n\n[brew]\nenabled = false # no\n";
    assert_eq!(
        with_look(text, &look(ThemeMode::Light, [])),
        text.replace("\"dark\"", "\"light\"")
    );
    let chosen = [
        (ThemeMode::Nineties, Background::Own),
        (ThemeMode::Neon, Background::Terminal),
    ];
    let backgrounds = "\n[app.backgrounds]\n90s = \"own\"\nneon = \"terminal\"\n";
    assert_eq!(
        with_look(text, &look(ThemeMode::Dark, chosen)),
        text.replace("\n[brew]", &format!("{backgrounds}\n[brew]"))
    );
}

#[test]
fn a_look_is_saved_in_a_new_file_and_in_a_section_on_one_line() {
    let after = look(ThemeMode::Neon, [(ThemeMode::Neon, Background::Terminal)]);
    assert_eq!(
        with_look("", &after),
        "[app]\ntheme = \"neon\"\n\n[app.backgrounds]\nneon = \"terminal\"\n"
    );
    let saved = with_look("app = { theme = \"dark\" }\n", &after);
    let config: Config = saved.parse().unwrap();
    assert_eq!(config.app.theme, "neon");
    assert_eq!(config.app.backgrounds, after.backgrounds);
}

// The user may have edited the rest of the file since the TUI read it.
#[test]
fn only_what_changed_of_the_look_is_written() {
    let text = "[app]\ntheme = \"90s\"\n[app.backgrounds]\nlight = \"own\"\n";
    let after = look(ThemeMode::Dark, [(ThemeMode::Dark, Background::Own)]);
    assert_eq!(with_look(text, &after), format!("{text}dark = \"own\"\n"));
}

#[test]
fn a_look_leaves_a_file_with_a_mistake_or_read_only_as_it_is() {
    for (text, read_only) in [("[app\n", false), ("app = 3\n", false), ("", true)] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(read_only);
        std::fs::set_permissions(&path, permissions).unwrap();
        let (dark, light) = (look(ThemeMode::Dark, []), look(ThemeMode::Light, []));
        assert!(save_look(&path, &dark, &light).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

// The address of a feed can hold a token.
#[cfg(unix)]
#[test]
fn a_saved_config_stays_a_link_and_can_be_read_by_its_owner_alone() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (real, link) = (dir.path().join("dotfile"), dir.path().join("config.toml"));
    std::fs::write(&real, "").unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    save_look(
        &link,
        &look(ThemeMode::Dark, []),
        &look(ThemeMode::Light, []),
    )
    .unwrap();
    assert!(link.is_symlink());
    assert!(std::fs::read_to_string(&real).unwrap().contains("light"));
    let mode = std::fs::metadata(&real).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}
