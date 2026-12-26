// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use chrono::Duration;
use ma_veille_core::look::ThemeMode;
use ratatui::layout::Rect;

// ── colors ────────────────────────────────────────────────────────────────

#[test]
fn the_terminal_background_is_used_by_the_chosen_themes_only() {
    let mut app = App::new(true, ThemeMode::Dark);
    app.terminal_background = vec![ThemeMode::Light];
    for theme in ThemeMode::ALL {
        app.look.theme = theme;
        let palette = View::new(true).palette(&app);
        let own = Palette::from(theme);
        let expected = if theme == ThemeMode::Light {
            Color::Reset
        } else {
            own.bg
        };
        assert_eq!(palette.bg, expected, "{theme:?}");
        assert_eq!(palette.fg, own.fg, "{theme:?}: the text stays its own");
    }
}

// ── centered_rect ─────────────────────────────────────────────────────────

#[test]
fn centered_rect_is_centered_in_area() {
    let area = Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 40,
    };
    let r = centered_rect(40, 20, area);
    assert_eq!(r.width, 40);
    assert_eq!(r.height, 20);
    // Should be horizontally centered: x = (100-40)/2 = 30
    assert_eq!(r.x, 30);
    // Should be vertically centered: y = (40-20)/2 = 10
    assert_eq!(r.y, 10);
}

#[test]
fn centered_rect_with_offset_area() {
    // Area starting at non-zero origin (e.g. nested layout)
    let area = Rect {
        x: 10,
        y: 5,
        width: 80,
        height: 30,
    };
    let r = centered_rect(40, 10, area);
    assert_eq!(r.width, 40);
    assert_eq!(r.height, 10);
    assert_eq!(r.x, 10 + (80 - 40) / 2); // 30
    assert_eq!(r.y, 5 + (30 - 10) / 2); // 15
}

#[test]
fn centered_rect_clamps_width_to_area() {
    let area = Rect {
        x: 0,
        y: 0,
        width: 30,
        height: 20,
    };
    let r = centered_rect(50, 10, area); // popup wider than area
    assert_eq!(r.width, 30); // clamped
    assert_eq!(r.x, 0); // no negative offset
}

#[test]
fn centered_rect_clamps_height_to_area() {
    let area = Rect {
        x: 0,
        y: 0,
        width: 80,
        height: 10,
    };
    let r = centered_rect(40, 30, area); // popup taller than area
    assert_eq!(r.height, 10); // clamped
    assert_eq!(r.y, 0);
}

// ── format_date ───────────────────────────────────────────────────────────

#[test]
fn format_date_absolute_is_yyyy_mm_dd() {
    let s = format_date(Utc::now(), false, Utc::now());
    assert_eq!(s.len(), 10);
    assert!(s.chars().nth(4) == Some('-'));
    assert!(s.chars().nth(7) == Some('-'));
}

#[test]
fn format_date_just_now() {
    let now = Utc::now();
    let dt = now - Duration::seconds(30);
    assert_eq!(format_date(dt, true, now), "just now");
}

#[test]
fn format_date_minutes_ago() {
    let now = Utc::now();
    let dt = now - Duration::minutes(45);
    assert_eq!(format_date(dt, true, now), "45m ago");
}

#[test]
fn format_date_hours_ago() {
    let now = Utc::now();
    let dt = now - Duration::hours(3);
    assert_eq!(format_date(dt, true, now), "3h ago");
}

#[test]
fn format_date_yesterday() {
    let now = Utc::now();
    let dt = now - Duration::hours(25);
    assert_eq!(format_date(dt, true, now), "yesterday");
}

#[test]
fn format_date_days_ago() {
    let now = Utc::now();
    let dt = now - Duration::days(5);
    assert_eq!(format_date(dt, true, now), "5d ago");
}

#[test]
fn format_date_old_falls_back_to_absolute() {
    let now = Utc::now();
    let dt = now - Duration::days(10);
    let s = format_date(dt, true, now);
    // Should fall back to YYYY-MM-DD for dates older than a week
    assert_eq!(s.len(), 10);
}

// ── truncate_chars ────────────────────────────────────────────────────────

#[test]
fn truncate_chars_short_string_unchanged() {
    assert_eq!(truncate_chars("hello", 10), "hello");
}

#[test]
fn truncate_chars_exact_length_unchanged() {
    assert_eq!(truncate_chars("hello", 5), "hello");
}

#[test]
fn truncate_chars_appends_ellipsis() {
    assert_eq!(truncate_chars("hello world", 5), "hello…");
}

#[test]
fn truncate_chars_handles_multibyte_unicode() {
    // "日本語テスト" = 6 chars, each 3 bytes — old byte-slice would panic
    assert_eq!(truncate_chars("日本語テスト", 3), "日本語…");
    assert_eq!(truncate_chars("日本語", 3), "日本語"); // exact, no ellipsis
}

// ── summary_text ──────────────────────────────────────────────────────────

fn rss(html: &str) -> String {
    summary_text(html, &SourceKind::Rss, 80)
}

#[test]
fn rss_summary_drops_tags() {
    assert_eq!(rss("<p>Hello <b>world</b></p>").trim(), "Hello world");
    assert_eq!(rss("<div><span>text</span></div>").trim(), "text");
}

#[test]
fn rss_summary_plain_text_unchanged() {
    assert_eq!(rss("plain text").trim(), "plain text");
    assert_eq!(rss(""), "");
}

// Regression (F11): entities stayed raw, e.g. `Tom &amp; Jerry` in 55 real items.
#[test]
fn rss_summary_decodes_entities() {
    let text = rss("Tom &amp; Jerry &#8217;s &lt;3 &eacute;t&eacute;");
    assert!(text.contains("Tom & Jerry ’s <3 été"), "{text:?}");
}

// Regression (F11): everything after a `<` that opens no tag disappeared.
#[test]
fn rss_summary_keeps_text_after_a_bare_less_than() {
    let text = rss("if a < b then c");
    assert!(text.contains("a < b then c"), "{text:?}");
}

// Regression (F11): block tags were dropped, so paragraphs ran together (582
// real items), while the source's own indentation came through.
#[test]
fn rss_summary_separates_paragraphs_lines_and_list_items() {
    let text = rss("<p>One</p><p>Two</p>Three<br>Four<ul><li>Five</li><li>Six</li></ul>");
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    for word in ["One", "Two", "Three", "Four"] {
        assert!(
            lines.contains(&word),
            "{word} not on its own line: {lines:?}"
        );
    }
    assert!(lines.iter().any(|l| l.ends_with("Five")), "{lines:?}");
    assert!(lines.iter().any(|l| l.ends_with("Six")), "{lines:?}");
}

#[test]
fn rss_summary_collapses_source_indentation() {
    let text = rss("<p>\n        Hello\n        world\n    </p>");
    assert_eq!(text.trim(), "Hello world", "{text:?}");
}

#[test]
fn rss_summary_drops_scripts_and_styles() {
    let text = rss("<style>p{color:red}</style><script>alert(1)</script><p>Body</p>");
    assert_eq!(text.trim(), "Body", "{text:?}");
}

// Feed text reaches the terminal: no escape sequence may pass through.
#[test]
fn summaries_carry_no_control_characters() {
    for kind in [SourceKind::Rss, SourceKind::Brew] {
        let text = summary_text("red \u{1b}[31mtext\u{7} done", &kind, 80);
        assert!(
            !text.chars().any(|c| c.is_control() && c != '\n'),
            "{kind:?}: {text:?}"
        );
    }
}

// Homebrew summaries are plain text written by ma-veille: lines kept, and `&` or
// `<` in a description are text (156 real items have one).
#[test]
fn brew_summary_is_shown_as_written() {
    let s = "Snippet manager & text expander <beta>\n\nVersion:  11.8.157\nHomepage: https://snippety.app/";
    assert_eq!(summary_text(s, &SourceKind::Brew, 80), s);
}

// Regression: summaries were laid out 10,000 columns wide, so an HTML table
// with one long cell (23 This Week in Rust issues have one) became lines of
// `─` and padding that wide, which the panel then wrapped into hundreds of rows.
#[test]
fn rss_summary_fits_the_panel_width() {
    let long = "word ".repeat(400);
    let html = format!(
        "<table><tr><td>a</td><td>{long}</td></tr><tr><td>b</td><td>c</td></tr></table><p>after</p>"
    );
    let text = summary_text(&html, &SourceKind::Rss, 60);
    let widest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
    assert!(
        widest <= 60,
        "a line of {widest} columns in a 60-column panel"
    );
    assert!(text.contains("after"), "{text:?}");
}
