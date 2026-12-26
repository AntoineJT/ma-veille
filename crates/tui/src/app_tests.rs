// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use chrono::Utc;
use ma_veille_core::models::{Item, SourceKind};

fn item(id: i64, source: &str, title: &str, read: bool) -> Item {
    Item {
        id,
        guid: format!("guid-{}", id),
        source_name: source.to_string(),
        title: title.to_string(),
        url: None,
        summary: None,
        published_at: None,
        fetched_at: Utc::now(),
        read,
        kind: SourceKind::Rss,
    }
}

// ── reload and sidebar actions, without a database ────────────────────────

/// What the database would return for `items`: counts per source (unread, total),
/// and source names by kind.
fn reload_of(items: Vec<Item>) -> Reload {
    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
    for i in &items {
        let c = counts.entry(i.source_name.clone()).or_default();
        c.0 += usize::from(!i.read);
        c.1 += 1;
    }
    let names = |kind: SourceKind| {
        let mut v: Vec<String> = items
            .iter()
            .filter(|i| i.kind == kind)
            .map(|i| i.source_name.clone())
            .collect();
        v.sort();
        v.dedup();
        v
    };
    Reload {
        newest_id: items.iter().map(|i| i.id).max(),
        sources: Ok((names(SourceKind::Rss), names(SourceKind::Brew))),
        counts: Ok(counts),
        items: Ok(items),
    }
}

fn reloaded(items: Vec<Item>) -> App {
    let mut app = App::new(true, ThemeMode::Dark);
    app.apply_reload(reload_of(items));
    app
}

fn select_sidebar(app: &mut App, source: &str) {
    let i = app
        .sidebar_entries
        .iter()
        .position(
            |e| matches!(e, SidebarEntry::Source(n) | SidebarEntry::Builtin(n) if n == source),
        )
        .unwrap();
    app.sources_state.select(Some(i));
}

#[test]
fn a_reload_part_that_fails_keeps_the_current_value_and_says_why() {
    let mut app = reloaded(vec![item(1, "A", "one", false)]);
    let mut failed = reload_of(vec![]);
    failed.items = Err("Could not load items: disk I/O error".into());
    app.apply_reload(failed);
    assert_eq!(app.items.len(), 1, "the items already shown were dropped");
    assert_eq!(
        app.status_message.as_deref(),
        Some("Could not load items: disk I/O error")
    );
}

#[test]
fn set_read_moves_the_source_unread_count_once() {
    let mut app = reloaded(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
    app.set_read(1, true);
    assert_eq!(app.source_counts["A"], (1, 2));
    app.set_read(1, true);
    assert_eq!(
        app.source_counts["A"],
        (1, 2),
        "marking read twice counted twice"
    );
    app.set_read(1, false);
    assert_eq!(app.source_counts["A"], (2, 2));
}

#[test]
fn hiding_the_filtered_source_drops_the_filter() {
    let mut app = reloaded(vec![item(1, "A", "one", false), item(2, "B", "two", false)]);
    app.source_filter = Some("A".into());
    app.toggle_hidden("B");
    assert_eq!(
        app.source_filter.as_deref(),
        Some("A"),
        "hiding another source"
    );
    app.toggle_hidden("A");
    assert_eq!(app.source_filter, None);
}

#[test]
fn filtering_on_a_hidden_source_shows_it_again() {
    let mut app = reloaded(vec![item(1, "A", "one", false), item(2, "B", "two", false)]);
    app.toggle_hidden("A");
    select_sidebar(&mut app, "A");
    assert!(app.filter_on_selected_source());
    assert!(!app.hidden_sources.contains("A"));
    assert_eq!(app.source_filter.as_deref(), Some("A"));
    assert_eq!(app.focus, Focus::Items);
    assert_eq!(app.filtered_items().len(), 1);
}

#[test]
fn filtering_on_a_section_header_changes_nothing() {
    let mut app = reloaded(vec![item(1, "A", "one", false)]);
    app.focus = Focus::Sources;
    app.sources_state.select(Some(1)); // "─ Feeds"
    assert!(matches!(app.sidebar_entries[1], SidebarEntry::Header(_)));
    assert!(!app.filter_on_selected_source());
    assert_eq!(app.focus, Focus::Sources);
    assert_eq!(app.source_filter, None);
}

#[test]
fn a_reload_that_empties_the_list_leaves_no_item_selected() {
    let mut app = reloaded(vec![item(1, "A", "one", false)]);
    assert_eq!(app.items_state.selected(), Some(0));
    app.apply_reload(reload_of(vec![]));
    assert_eq!(app.items_state.selected(), None);
    app.apply_reload(reload_of(vec![item(2, "A", "two", false)]));
    assert_eq!(app.items_state.selected(), Some(0));
}

fn app_with_items(items: Vec<Item>) -> App {
    let mut app = App::new(true, ThemeMode::Dark);
    app.items = items;
    app
}

// ── filtered_items ────────────────────────────────────────────────────────

#[test]
fn filtered_items_no_filter_returns_all() {
    let app = app_with_items(vec![item(1, "A", "one", false), item(2, "B", "two", true)]);
    assert_eq!(app.filtered_items().len(), 2);
}

#[test]
fn filtered_items_source_filter() {
    let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "B", "two", false)]);
    app.source_filter = Some("A".to_string());
    let filtered = app.filtered_items();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].source_name, "A");
}

#[test]
fn filtered_items_text_filter_case_insensitive() {
    let mut app = app_with_items(vec![
        item(1, "A", "Rust 2024 Edition", false),
        item(2, "A", "Go generics deep dive", false),
    ]);
    app.filter_text = "rust".to_string();
    assert_eq!(app.filtered_items().len(), 1);
    assert_eq!(app.filtered_items()[0].id, 1);
}

#[test]
fn filtered_items_combined_filters() {
    let mut app = app_with_items(vec![
        item(1, "A", "Rust news", false),
        item(2, "B", "Rust release", false),
        item(3, "A", "Go news", false),
    ]);
    app.source_filter = Some("A".to_string());
    app.filter_text = "rust".to_string();
    assert_eq!(app.filtered_items().len(), 1);
    assert_eq!(app.filtered_items()[0].id, 1);
}

// ── apply_highlights ──────────────────────────────────────────────────────

#[test]
fn apply_highlights_no_op_on_first_load() {
    // Regression: on first load app.items is empty so old_counts is empty.
    // apply_highlights must not mark anything as new (existing DB items
    // were already there before the TUI launched).
    let mut app = app_with_items(vec![
        item(1, "A", "existing", false),
        item(2, "B", "existing", false),
    ]);
    app.apply_highlights(None); // last_seen_id is None: first load
    assert!(
        app.highlight_sources.is_empty(),
        "first load must not highlight any source"
    );
}

#[test]
fn apply_highlights_detects_genuinely_new_items() {
    // After the first load, a subsequent reload with more items should
    // highlight only the sources that gained items.
    let mut app = app_with_items(vec![item(1, "A", "old", false), item(2, "B", "old", false)]);
    app.apply_highlights(None); // first load: ids up to 2 seen

    // Simulate DB returning one new item for A, none for B
    app.items.push(item(3, "A", "new", false));
    app.apply_highlights(None);

    assert!(app.highlight_sources.contains_key("A"), "A gained an item");
    assert!(
        !app.highlight_sources.contains_key("B"),
        "B did not gain items"
    );
}

#[test]
fn apply_highlights_ignores_sources_with_unchanged_count() {
    let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
    app.apply_highlights(None); // first load
    app.apply_highlights(None); // same items: nothing new
    assert!(app.highlight_sources.is_empty());
}

// ── hidden sources ───────────────────────────────────────────────────────

#[test]
fn toggle_hidden_adds_source() {
    let mut app = App::new(true, ThemeMode::Dark);
    app.toggle_hidden("Feed A");
    assert!(app.hidden_sources.contains("Feed A"));
}

#[test]
fn toggle_hidden_removes_source() {
    let mut app = App::new(true, ThemeMode::Dark);
    app.toggle_hidden("Feed A");
    app.toggle_hidden("Feed A");
    assert!(!app.hidden_sources.contains("Feed A"));
}

#[test]
fn filtered_items_excludes_hidden_source() {
    let mut app = app_with_items(vec![
        item(1, "A", "visible", false),
        item(2, "B", "hidden", false),
    ]);
    app.toggle_hidden("B");
    let filtered = app.filtered_items();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, 1);
}

#[test]
fn filtered_items_all_hidden_returns_empty() {
    let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
    app.toggle_hidden("A");
    assert!(app.filtered_items().is_empty());
}

#[test]
fn filtered_items_unhide_restores_items() {
    let mut app = app_with_items(vec![item(1, "A", "one", false)]);
    app.toggle_hidden("A");
    assert!(app.filtered_items().is_empty());
    app.toggle_hidden("A");
    assert_eq!(app.filtered_items().len(), 1);
}

#[test]
fn hidden_source_and_highlight_are_independent() {
    // A source can be hidden (no items shown) and highlighted (new items
    // notification) at the same time — the two sets are orthogonal.
    let mut app = App::new(true, ThemeMode::Dark);
    app.toggle_hidden("Feed A");
    app.highlight_sources
        .insert("Feed A".to_string(), std::time::Instant::now());
    assert!(app.hidden_sources.contains("Feed A"));
    assert!(app.highlight_sources.contains_key("Feed A"));
}

#[test]
fn selecting_hidden_source_after_unhide_shows_its_items() {
    // Regression: selecting a hidden source auto-unhides it so items appear.
    // This tests the model state after the tui.rs flow: toggle_hidden then
    // set source_filter.
    let mut app = app_with_items(vec![
        item(1, "A", "article", false),
        item(2, "B", "other", false),
    ]);
    app.toggle_hidden("A"); // hide A
    assert!(app.filtered_items().iter().all(|i| i.source_name != "A"));

    // Simulate tui.rs "select hidden source" flow: unhide then filter
    app.toggle_hidden("A");
    app.source_filter = Some("A".to_string());
    let filtered = app.filtered_items();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, 1);
}

#[test]
fn source_filter_and_hidden_together_returns_empty() {
    // Documents the raw model behaviour: if source_filter and hidden_sources
    // both name "A", filtered_items is empty. The tui layer prevents this
    // from happening by auto-unhiding on select, but the model is correct.
    let mut app = app_with_items(vec![item(1, "A", "article", false)]);
    app.source_filter = Some("A".to_string());
    app.toggle_hidden("A");
    assert!(app.filtered_items().is_empty());
}

#[test]
fn source_filter_none_shows_all_visible_sources() {
    // With no filter, all non-hidden sources are visible.
    let mut app = app_with_items(vec![
        item(1, "A", "a1", false),
        item(2, "B", "b1", false),
        item(3, "B", "b2", false),
    ]);
    app.toggle_hidden("A");
    let filtered = app.filtered_items();
    assert_eq!(filtered.len(), 2);
    assert!(filtered.iter().all(|i| i.source_name == "B"));
}

// ── navigation ────────────────────────────────────────────────────────────

#[test]
fn next_item_advances_selection() {
    let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
    app.items_state.select(Some(0));
    app.next_item();
    assert_eq!(app.items_state.selected(), Some(1));
}

#[test]
fn next_item_clamps_at_end() {
    let mut app = app_with_items(vec![item(1, "A", "one", false)]);
    app.items_state.select(Some(0));
    app.next_item();
    assert_eq!(app.items_state.selected(), Some(0));
}

#[test]
fn prev_item_moves_back() {
    let mut app = app_with_items(vec![item(1, "A", "one", false), item(2, "A", "two", false)]);
    app.items_state.select(Some(1));
    app.prev_item();
    assert_eq!(app.items_state.selected(), Some(0));
}

#[test]
fn jump_top_and_bottom() {
    let mut app = app_with_items(vec![
        item(1, "A", "one", false),
        item(2, "A", "two", false),
        item(3, "A", "three", false),
    ]);
    app.jump_bottom();
    assert_eq!(app.items_state.selected(), Some(2));
    app.jump_top();
    assert_eq!(app.items_state.selected(), Some(0));
}

#[test]
fn next_source_skips_headers() {
    let mut app = App::new(false, ThemeMode::Dark);
    app.sidebar_entries = vec![
        SidebarEntry::All,
        SidebarEntry::Header("─ Feeds".to_string()),
        SidebarEntry::Source("Feed A".to_string()),
    ];
    app.sources_state.select(Some(0));
    app.next_source();
    // Header at index 1 should be skipped, landing on Feed A at index 2
    assert_eq!(app.sources_state.selected(), Some(2));
}

#[test]
fn prev_source_skips_headers() {
    let mut app = App::new(false, ThemeMode::Dark);
    app.sidebar_entries = vec![
        SidebarEntry::All,
        SidebarEntry::Header("─ Feeds".to_string()),
        SidebarEntry::Source("Feed A".to_string()),
    ];
    app.sources_state.select(Some(2));
    app.prev_source();
    // Header at index 1 should be skipped, landing on All at index 0
    assert_eq!(app.sources_state.selected(), Some(0));
}

#[test]
fn next_source_does_not_get_stuck_on_trailing_header() {
    // Regression: old code did (i+1).min(len-1) once — if the next entry was
    // a Header AND happened to be the last entry, the skip would clamp back to
    // the same Header and selection would freeze.
    let mut app = App::new(false, ThemeMode::Dark);
    app.sidebar_entries = vec![
        SidebarEntry::All,
        SidebarEntry::Source("Feed A".to_string()),
        SidebarEntry::Header("─ Built-in".to_string()), // header at the end
    ];
    app.sources_state.select(Some(1)); // on Feed A
    app.next_source();
    // Cannot advance past the trailing header — should stay on the last
    // non-header entry rather than landing on the header.
    let selected = app.sources_state.selected().unwrap();
    assert!(
        !matches!(app.sidebar_entries[selected], SidebarEntry::Header(_)),
        "next_source must never leave selection on a Header"
    );
}

#[test]
fn next_source_skips_multiple_consecutive_headers() {
    let mut app = App::new(false, ThemeMode::Dark);
    app.sidebar_entries = vec![
        SidebarEntry::All,
        SidebarEntry::Header("─ Section 1".to_string()),
        SidebarEntry::Header("─ Section 2".to_string()),
        SidebarEntry::Source("Feed A".to_string()),
    ];
    app.sources_state.select(Some(0));
    app.next_source();
    // Both headers at 1 and 2 should be skipped, landing on Feed A at 3
    assert_eq!(app.sources_state.selected(), Some(3));
}

// ── suggest_name ──────────────────────────────────────────────────────────

#[test]
fn suggest_name_extracts_domain() {
    assert_eq!(
        suggest_name("https://this-week-in-rust.org/rss.xml"),
        "this-week-in-rust.org"
    );
    assert_eq!(
        suggest_name("https://news.ycombinator.com/rss"),
        "news.ycombinator.com"
    );
    assert_eq!(suggest_name("http://example.com/feed"), "example.com");
}

#[test]
fn suggest_name_strips_trailing_slash() {
    assert_eq!(suggest_name("https://example.com/"), "example.com");
}

#[test]
fn a_suggested_name_holds_nothing_private_of_the_address() {
    for url in [
        "https://example.com?token=secret",
        "HTTPS://example.com/rss?token=secret",
        "https://me:secret@example.com/rss",
        "https://example.com#secret",
    ] {
        assert_eq!(suggest_name(url), "example.com", "{url}");
    }
}

#[test]
fn a_shown_address_hides_what_may_be_private() {
    for (url, shown) in [
        ("https://lwn.net/rss", "lwn.net/rss"),
        ("http://lwn.net/rss", "http://lwn.net/rss"),
        (
            "https://git.example/a.atom?feed_token=secret",
            "git.example/a.atom?…",
        ),
        ("https://git.example?feed_token=secret", "git.example/?…"),
        ("https://me:secret@git.example/a", "…@git.example/a"),
        (
            "http://me:secret@git.example/a?b=c",
            "http://…@git.example/a?…",
        ),
        (
            "https://medium.com/feed/@someone",
            "medium.com/feed/@someone",
        ),
        ("https://me:sec/ret@git.example/a", "not a web address"),
        ("https://me:sec#ret@git.example/a", "not a web address"),
    ] {
        assert_eq!(shown_address(url), shown);
    }
}

#[test]
fn no_name_is_suggested_for_what_is_not_a_web_address() {
    for text in ["not-a-url", "https://me:sec/ret@example.com/rss"] {
        assert_eq!(suggest_name(text), "", "{text}");
    }
}

// ── AddFeedState ──────────────────────────────────────────────────────────

#[test]
fn add_feed_switch_field_url_to_name_auto_suggests() {
    let mut s = AddFeedState::open();
    s.url = "https://example.com/rss".to_string();
    assert_eq!(s.field, AddFeedField::Url);
    s.switch_field();
    assert_eq!(s.field, AddFeedField::Name);
    assert_eq!(s.name, "example.com"); // auto-suggested
}

#[test]
fn add_feed_switch_field_does_not_overwrite_existing_name() {
    let mut s = AddFeedState::open();
    s.url = "https://example.com/rss".to_string();
    s.name = "My Feed".to_string();
    s.switch_field();
    assert_eq!(s.name, "My Feed"); // existing name preserved
}

#[test]
fn add_feed_switch_field_name_to_url() {
    let mut s = AddFeedState::open();
    s.field = AddFeedField::Name;
    s.switch_field();
    assert_eq!(s.field, AddFeedField::Url);
}

#[test]
fn add_feed_active_input_mut_returns_correct_field() {
    let mut s = AddFeedState::open();
    s.field = AddFeedField::Url;
    s.active_input_mut().push_str("https://");
    assert_eq!(s.url, "https://");
    assert!(s.name.is_empty());

    s.field = AddFeedField::Name;
    s.active_input_mut().push_str("My Feed");
    assert_eq!(s.name, "My Feed");
}

// ── terminal background ──────────────────────────────────────────────────

#[test]
fn the_terminal_background_is_used_by_the_chosen_themes_only() {
    let mut app = App::new(true, ThemeMode::Dark);
    app.terminal_background = vec![ThemeMode::Light];
    for theme in ThemeMode::ALL {
        app.set_theme(theme, true);
        let own = Palette::from(theme);
        let expected = if theme == ThemeMode::Light {
            Color::Reset
        } else {
            own.bg
        };
        assert_eq!(app.palette.bg, expected, "{theme:?}");
        assert_eq!(app.palette.fg, own.fg, "{theme:?}: the text stays its own");
    }
}

#[test]
fn toggling_the_terminal_background_acts_on_the_current_theme_and_says_so() {
    let mut app = App::new(true, ThemeMode::Dark);
    app.toggle_terminal_background();
    assert_eq!(app.palette.bg, Color::Reset);
    assert!(app.confirmation.is_some());

    app.set_theme(ThemeMode::Nineties, true);
    assert_eq!(app.palette.bg, Palette::nineties().bg, "not chosen for 90s");

    app.set_theme(ThemeMode::Dark, true);
    assert_eq!(app.palette.bg, Color::Reset, "still chosen for dark");
    app.toggle_terminal_background();
    assert_eq!(app.palette.bg, Palette::dark().bg);
}
