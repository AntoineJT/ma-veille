// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use ma_veille_core::models::{NewItem, SourceKind};

fn reread_names(path: &Path) -> Option<Vec<String>> {
    Some(reread_feeds(path)?.into_iter().map(|f| f.name).collect())
}

// Regression: while an editor saved config.toml (file renamed away, or truncated
// before being written), the reread found no feed, so every feed vanished from
// the TUI for a poll and a filter on one of them was reset to All.
#[test]
fn config_being_saved_keeps_the_last_feed_list() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    assert_eq!(reread_names(&path), None, "missing file");
    std::fs::write(&path, "").unwrap();
    assert_eq!(reread_names(&path), None, "empty file");
    std::fs::write(&path, "[[feeds]]\nname = \"A\"\nurl = ").unwrap();
    assert_eq!(reread_names(&path), None, "half-written file");
    std::fs::write(&path, "[[feeds]]\nname = \"A\"\nurl = \"u\"\n").unwrap();
    assert_eq!(reread_names(&path), Some(["A".to_string()].into()));
    // A saved file with no feed left is a real removal, not a save in progress.
    std::fs::write(&path, "[app]\ntheme = \"default\"\n").unwrap();
    assert_eq!(reread_names(&path), Some(Default::default()));
}

// Regression: a typo in `theme =` silently fell back to dark.
#[test]
fn an_unknown_theme_name_falls_back_to_dark_and_says_so() {
    assert_eq!(configured_theme("neon"), (ThemeMode::Neon, None));
    let (theme, warning) = configured_theme("noen");
    assert_eq!(theme, ThemeMode::Dark);
    let warning = warning.expect("a typo must be reported");
    assert!(
        warning.contains("noen") && warning.contains("neon"),
        "{warning}"
    );
}

#[test]
fn the_configured_terminal_background_picks_the_themes_that_suit_it() {
    let configured =
        |value| configured_terminal_background(value, || panic!("{value}: the terminal was asked"));
    assert_eq!(configured("off"), (vec![], None));
    assert_eq!(
        configured("dark"),
        (vec![ThemeMode::Dark, ThemeMode::Nineties], None)
    );
    assert_eq!(configured("light"), (vec![ThemeMode::Light], None));
    let (themes, warning) = configured("ligth");
    assert_eq!(themes, vec![]);
    assert!(warning.is_some_and(|w| w.contains("ligth")));
}

#[test]
fn an_automatic_terminal_background_follows_the_terminals_answer() {
    let auto = |color| configured_terminal_background("auto", || color);
    let (black, white) = (Color::Rgb(0, 0, 0), Color::Rgb(255, 255, 255));
    assert_eq!(
        auto(Some(black)),
        (vec![ThemeMode::Dark, ThemeMode::Nineties], None)
    );
    assert_eq!(auto(Some(white)), (vec![ThemeMode::Light], None));
    for unusable in [None, Some(Color::Rgb(128, 128, 128))] {
        assert_eq!(auto(unusable), (vec![], None), "{unusable:?}");
    }
}

#[test]
fn the_items_are_read_again_only_after_a_change() {
    let folder = tempfile::tempdir().unwrap();
    let config = folder.path().join("config.toml");
    let feed = "[[feeds]]\nname = \"A\"\nurl = \"https://a.example\"\n";
    std::fs::write(&config, feed).unwrap();
    let db = Db::open_in_memory().unwrap();
    let item = NewItem {
        guid: "guid".to_string(),
        known_by_link: false,
        source_name: "A".to_string(),
        title: Some("one".to_string()),
        url: None,
        summary: None,
        published_at: None,
        fetched_at: chrono::Utc::now(),
        kind: SourceKind::Rss,
    };
    assert_eq!(db.daemon().insert_items(&[item], "test"), 1);
    let mut app = App::new(true, ThemeMode::Dark);
    let mut loaded = None;
    // The items come back only when they are read again.
    let mut reads = |app: &mut App| {
        app.items.clear();
        reload_if_changed(&db, app, &config, &mut loaded);
        !app.items.is_empty()
    };
    assert!(reads(&mut app), "the first time");
    assert!(!reads(&mut app), "nothing changed");
    db.mark_read(1, true).unwrap();
    assert!(reads(&mut app), "a write");
    assert!(!reads(&mut app), "that write was seen");
    std::fs::write(&config, format!("{feed}enabled = false\n")).unwrap();
    assert!(reads(&mut app), "the feeds of config.toml");
    app.reload_error = Some("locked".to_string());
    assert!(reads(&mut app), "the last reload failed");
}
