// SPDX-License-Identifier: GPL-3.0-or-later

use chrono::{Local, Utc};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Cell, Clear, List, ListItem, Paragraph, Row, Table, Wrap},
};

use crate::app::{AddFeedField, App, Focus, HIGHLIGHT_DURATION_MS, RenderedSummary, SidebarEntry};
use crate::models::SourceKind;

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    paint(f, app, area);

    // Outer vertical split: main area + status bar
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(area);

    // Horizontal split: sources sidebar | items list | detail pane
    let horizontal = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(18),
            Constraint::Percentage(42),
            Constraint::Percentage(40),
        ])
        .split(vertical[0]);

    draw_sources(f, app, horizontal[0]);
    draw_items(f, app, horizontal[1]);
    draw_detail(f, app, horizontal[2]);
    draw_status(f, app, vertical[1]);

    if app.show_help {
        draw_help(f, app, area);
    }
    if app.add_feed.active {
        draw_add_feed(f, app, area);
    }
}

/// Fills `area` with the theme's background and text color, which every widget drawn
/// on top keeps unless it sets its own: the terminal's colors are never shown.
fn paint(f: &mut Frame, app: &App, area: Rect) {
    let base = Style::default().bg(app.palette.bg).fg(app.palette.fg);
    f.render_widget(Block::default().style(base), area);
}

/// A focused panel's title takes the accent of its border; an unfocused one stays in
/// the text color, the border being drawn in a color too faint for text.
fn title_style(app: &App, pane: Focus) -> Style {
    if app.focus == pane {
        Style::default().fg(app.palette.focused_border)
    } else {
        Style::default().fg(app.palette.fg)
    }
}

fn border_style(app: &App, pane: Focus) -> Style {
    if app.focus == pane {
        Style::default().fg(app.palette.focused_border)
    } else {
        Style::default().fg(app.palette.border_fg)
    }
}

fn draw_sources(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .title(" Sources ")
        .borders(Borders::ALL)
        .border_style(border_style(app, Focus::Sources))
        .title_style(title_style(app, Focus::Sources));

    // Counted by the database over every item: the loaded list lacks the read ones
    // when they are hidden.
    let counts = &app.source_counts;
    let (total_unread, total) = counts
        .values()
        .fold((0, 0), |(u, t), &(su, st)| (u + su, t + st));

    let section_style = Style::default().fg(app.palette.section_fg);
    let brew_style = Style::default().fg(app.palette.brew_fg);
    let hidden_style = Style::default().fg(app.palette.read_fg);
    let active_style = Style::default()
        .fg(app.palette.focused_border)
        .add_modifier(Modifier::BOLD);
    let highlight_style = Style::default()
        .fg(app.palette.unread_dot)
        .add_modifier(Modifier::BOLD);

    let is_highlighted = |name: &str| -> bool {
        app.highlight_sources
            .get(name)
            .is_some_and(|t| t.elapsed().as_millis() < HIGHLIGHT_DURATION_MS)
    };
    let is_active = |name: &str| -> bool { app.source_filter.as_deref() == Some(name) };

    // Priority: new-items highlight > active filter > hidden > default
    let source_style = |name: &str, default: Style| -> Style {
        if is_highlighted(name) {
            highlight_style
        } else if is_active(name) {
            active_style
        } else if app.hidden_sources.contains(name) {
            hidden_style
        } else {
            default
        }
    };

    let source_prefix = |name: &str, base: &str| -> String {
        if is_active(name) {
            format!("► {}", base)
        } else if app.hidden_sources.contains(name) {
            format!("· {}", base)
        } else {
            base.to_string()
        }
    };

    let rows: Vec<ListItem> = app
        .sidebar_entries
        .iter()
        .map(|entry| match entry {
            SidebarEntry::All => {
                let label = format!("All ({}/{})", total_unread, total);
                let style = if app.source_filter.is_none() {
                    active_style
                } else {
                    Style::default()
                };
                ListItem::new(Span::styled(label, style))
            }
            SidebarEntry::Header(title) => {
                ListItem::new(Span::styled(title.clone(), section_style))
            }
            SidebarEntry::Source(name) => {
                let (u, t) = counts.get(name.as_str()).copied().unwrap_or((0, 0));
                let base = format!("{} ({}/{})", truncate_chars(name, 13), u, t);
                let label = source_prefix(name, &base);
                ListItem::new(Span::styled(label, source_style(name, Style::default())))
            }
            SidebarEntry::Builtin(name) => {
                let (u, t) = counts.get(name.as_str()).copied().unwrap_or((0, 0));
                let base = format!("⌘ {} ({}/{})", truncate_chars(name, 11), u, t);
                let label = source_prefix(name, &base);
                ListItem::new(Span::styled(label, source_style(name, brew_style)))
            }
        })
        .collect();

    let list = List::new(rows)
        .block(block)
        .highlight_style(
            Style::default()
                .bg(app.palette.highlight_bg)
                .fg(app.palette.highlight_fg)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");

    f.render_stateful_widget(list, area, &mut app.sources_state);
}

fn draw_items(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .title(if app.filtering || !app.filter_text.is_empty() {
            format!(" Items  / {} ", app.filter_text)
        } else {
            " Items ".to_string()
        })
        .borders(Borders::ALL)
        .border_style(border_style(app, Focus::Items))
        .title_style(title_style(app, Focus::Items));

    let unread_dot_color = app.palette.unread_dot;
    let read_fg = app.palette.read_fg;
    let source_fg = app.palette.source_fg;
    let date_fg = app.palette.date_fg;
    let brew_fg = app.palette.brew_fg;

    // Collect rows without holding a borrow on app (needed for items_state later)
    let rows: Vec<Row> = {
        let filtered = app.filtered_items();
        filtered
            .iter()
            .map(|item| {
                let dot = if !item.read { "●" } else { " " };
                let dot_style = if !item.read {
                    Style::default().fg(unread_dot_color)
                } else {
                    Style::default()
                };
                let title_style = if !item.read {
                    Style::default().add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(read_fg)
                };
                let src_color = if item.kind == SourceKind::Brew {
                    brew_fg
                } else {
                    source_fg
                };
                let date = format_date(item.fetched_at, app.relative_dates, app.now());
                Row::new(vec![
                    Cell::from(Span::styled(dot, dot_style)),
                    Cell::from(Span::styled(item.title.clone(), title_style)),
                    Cell::from(Span::styled(
                        item.source_name.clone(),
                        Style::default().fg(src_color),
                    )),
                    Cell::from(Span::styled(date, Style::default().fg(date_fg))),
                ])
            })
            .collect()
    };

    let widths = [
        Constraint::Length(2),
        Constraint::Min(20),
        Constraint::Length(16),
        Constraint::Length(10),
    ];

    let table = Table::new(rows, widths)
        .block(block)
        .row_highlight_style(
            Style::default()
                .bg(app.palette.highlight_bg)
                .fg(app.palette.highlight_fg),
        )
        .highlight_symbol("▶ ");

    f.render_stateful_widget(table, area, &mut app.items_state);
}

fn draw_detail(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .title(" Detail ")
        .borders(Borders::ALL)
        .border_style(border_style(app, Focus::Detail))
        .title_style(title_style(app, Focus::Detail));

    let Some(item) = app.selected_item() else {
        f.render_widget(Paragraph::new("No item selected").block(block), area);
        return;
    };

    let kind_label = match item.kind {
        SourceKind::Rss => "RSS",
        SourceKind::Brew => "Homebrew",
    };

    let date = item
        .fetched_at
        .with_timezone(&Local)
        .format("%Y-%m-%d %H:%M")
        .to_string();

    let label_style = Style::default().fg(app.palette.source_fg);
    let url_style = Style::default().fg(app.palette.url_fg);
    let divider_style = Style::default().fg(app.palette.section_fg);

    let mut lines: Vec<Line> = vec![
        Line::from(vec![
            Span::styled("Title:  ", label_style),
            Span::styled(
                item.title.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("Source: ", label_style),
            Span::raw(format!("{} ({})", item.source_name, kind_label)),
        ]),
        Line::from(vec![Span::styled("Date:   ", label_style), Span::raw(date)]),
    ];

    if let Some(url) = &item.url {
        lines.push(Line::from(vec![
            Span::styled("URL:    ", label_style),
            Span::styled(url.clone(), url_style),
        ]));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "─".repeat(area.width.saturating_sub(2) as usize),
        divider_style,
    )));
    lines.push(Line::from(""));

    if let Some(summary) = &item.summary {
        let width = area.width.saturating_sub(2) as usize;
        let mut cache = app.rendered_summary.borrow_mut();
        let fresh = cache
            .as_ref()
            .is_some_and(|c| c.width == width && c.summary == *summary);
        if !fresh {
            *cache = Some(RenderedSummary {
                summary: summary.clone(),
                width,
                text: summary_text(summary, &item.kind, width),
            });
        }
        let plain = &cache.as_ref().expect("just filled").text;
        for l in plain.lines() {
            lines.push(Line::from(l.to_string()));
        }
    }

    let paragraph = Paragraph::new(Text::from(lines))
        .block(block)
        .wrap(Wrap { trim: false });

    // Clamp the scroll to the wrapped content, which only the render knows: past
    // the last line the panel would go blank. line_count includes the top and
    // bottom borders but wraps at the width it is given, so pass the inner width.
    let total = paragraph.line_count(area.width.saturating_sub(2));
    let max_scroll = u16::try_from(total)
        .unwrap_or(u16::MAX)
        .saturating_sub(area.height);
    app.detail_scroll = app.detail_scroll.min(max_scroll);

    f.render_widget(paragraph.scroll((app.detail_scroll, 0)), area);
}

fn draw_status(f: &mut Frame, app: &mut App, area: Rect) {
    let keys = if let Some(message) = &app.status_message {
        format!(" {message}")
    } else if app.filtering {
        " [Enter] Confirm  [Esc] Cancel filter ".to_string()
    } else {
        let theme = format!("[T] Theme ({})", app.theme.name());
        let dates = format!(
            "[d] Dates ({})",
            if app.relative_dates { "rel" } else { "abs" }
        );
        // Display order, each hint with its priority: 0 is always shown, then
        // the lowest numbers win when the bar does not fit the terminal width.
        let hints: [(u8, &str); 12] = [
            (1, "[j/k] Navigate"),
            (4, "[Tab] Switch"),
            (2, "[o] Open"),
            (6, "[r] Read"),
            (7, "[u] Unread"),
            (8, "[h] Hide"),
            (5, "[+] Add feed"),
            (3, "[/] Filter"),
            (9, &theme),
            (10, &dates),
            (0, "[?] Help"),
            (0, "[q] Quit"),
        ];
        fit_hints(&hints, area.width as usize)
    };
    let para = Paragraph::new(keys).style(
        Style::default()
            .bg(app.palette.status_bg)
            .fg(app.palette.status_fg),
    );
    f.render_widget(para, area);
}

/// Join as many whole hints as fit in `width`, keeping their display order.
/// Hints are taken by priority (lowest first); priority 0 is always kept.
fn fit_hints(hints: &[(u8, &str)], width: usize) -> String {
    const SEP: &str = "  ";
    let mut by_priority: Vec<usize> = (0..hints.len()).collect();
    by_priority.sort_by_key(|&i| hints[i].0);

    let mut kept = vec![false; hints.len()];
    let mut used = 1; // leading space
    for i in by_priority {
        let (priority, hint) = hints[i];
        let cost = hint.chars().count() + if used > 1 { SEP.len() } else { 0 };
        if priority == 0 || used + cost <= width {
            kept[i] = true;
            used += cost;
        }
    }

    let shown: Vec<&str> = hints
        .iter()
        .zip(&kept)
        .filter(|(_, k)| **k)
        .map(|((_, h), _)| *h)
        .collect();
    format!(" {}", shown.join(SEP))
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect {
        x,
        y,
        width: width.min(area.width),
        height: height.min(area.height),
    }
}

fn draw_help(f: &mut Frame, app: &mut App, area: Rect) {
    let lines: Vec<Line> = vec![
        Line::from(Span::styled(
            "  Navigation",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from("  j / k / ↑↓    Move selection"),
        Line::from("  Tab           Switch panel"),
        Line::from("  g / G         Top / Bottom"),
        Line::from(""),
        Line::from(Span::styled(
            "  Items",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from("  o / Enter     Open URL in browser"),
        Line::from("  r             Toggle read/unread"),
        Line::from("  u             Show all / unread only"),
        Line::from(""),
        Line::from(Span::styled(
            "  Sources",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from("  Enter         Filter by source"),
        Line::from("  h             Hide / show source"),
        Line::from("  +             Add a new feed"),
        Line::from(""),
        Line::from(Span::styled(
            "  Add Feed modal",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from("  Tab           Switch URL / Name field"),
        Line::from("  Enter         Confirm  •  Esc  Cancel"),
        Line::from(""),
        Line::from(Span::styled(
            "  Display",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from("  d             Toggle relative/absolute dates"),
        Line::from("  /             Text filter  [Esc] to clear"),
        Line::from(format!(
            "  T             Cycle theme (current: {})",
            app.theme.name()
        )),
        Line::from(""),
        Line::from("  ?             Toggle this help"),
        Line::from("  q / Ctrl+C    Quit"),
        Line::from(""),
        // Notice recommended by the FSF for interactive GPL programs ("How to
        // Apply These Terms to Your New Programs"). Lines are kept within the
        // 46-column inner width of this popup (width 48 minus both borders).
        Line::from(Span::styled(
            "  License",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from("  ma-veille  Copyright (C) 2026"),
        Line::from("  Antoine James Tournepiche"),
        Line::from("  GPL-3.0-or-later.  ABSOLUTELY NO WARRANTY."),
        Line::from("  Free software — redistribution welcome"),
        Line::from("  under certain conditions."),
    ];

    let height = lines.len() as u16 + 2;
    let width = 48u16;
    let popup_area = centered_rect(width, height, area);

    // On a terminal shorter than the help, it scrolls. The offset is clamped here,
    // where the visible height is known, so a key press past the end has no effect.
    let visible = popup_area.height.saturating_sub(2);
    let max_scroll = (lines.len() as u16).saturating_sub(visible);
    app.help_scroll = app.help_scroll.min(max_scroll);

    let mut block = Block::default()
        .title(format!(" Help — ma-veille {} ", env!("CARGO_PKG_VERSION")))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.palette.focused_border));
    if max_scroll > 0 {
        let hint = match (app.help_scroll > 0, app.help_scroll < max_scroll) {
            (false, _) => " ↓ more  j/k ↑↓ ",
            (true, true) => " ↑↓ more  j/k ↑↓ ",
            (true, false) => " ↑ more  j/k ↑↓ ",
        };
        block = block.title_bottom(Line::from(hint).right_aligned());
    }

    f.render_widget(Clear, popup_area);
    paint(f, app, popup_area);
    f.render_widget(
        Paragraph::new(Text::from(lines))
            .block(block)
            .scroll((app.help_scroll, 0)),
        popup_area,
    );
}

fn draw_add_feed(f: &mut Frame, app: &App, area: Rect) {
    let s = &app.add_feed;
    let url_active = s.field == AddFeedField::Url;
    let active_style = Style::default()
        .fg(app.palette.focused_border)
        .add_modifier(Modifier::BOLD);
    let inactive_style = Style::default().fg(app.palette.read_fg);

    // Modal inner width = 56 - 2 borders = 54. Label = 7 chars. Cursor = 1 char.
    // Max text visible = 54 - 7 - 1 = 46 chars. Truncate from the left so the
    // end (where the user is typing) is always visible.
    let input_display = |value: &str, active: bool| -> String {
        const MAX: usize = 46;
        let display = if value.chars().count() > MAX {
            value
                .chars()
                .rev()
                .take(MAX)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        } else {
            value.to_string()
        };
        if active {
            format!("{}█", display)
        } else {
            display
        }
    };

    let mut lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "  URL  ",
                if url_active {
                    active_style
                } else {
                    inactive_style
                },
            ),
            Span::raw(input_display(&s.url, url_active)),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "  Name ",
                if !url_active {
                    active_style
                } else {
                    inactive_style
                },
            ),
            Span::raw(input_display(&s.name, !url_active)),
        ]),
        Line::from(""),
    ];

    if let Some(err) = &s.error {
        lines.push(Line::from(Span::styled(
            format!("  ⚠ {}", err),
            Style::default().fg(app.palette.unread_dot),
        )));
    } else if let Some(status) = &s.status {
        lines.push(Line::from(Span::styled(
            format!("  ✓ {}", status),
            Style::default().fg(app.palette.brew_fg),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "  [Tab] switch field  [Enter] confirm  [Esc] cancel",
            Style::default().fg(app.palette.section_fg),
        )));
    }

    let height = lines.len() as u16 + 2;
    let popup_area = centered_rect(56, height, area);

    let block = Block::default()
        .title(" Add Feed ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.palette.focused_border));

    f.render_widget(Clear, popup_area);
    paint(f, app, popup_area);
    f.render_widget(Paragraph::new(Text::from(lines)).block(block), popup_area);
}

/// Format a UTC datetime as relative to `now` ("2h ago") or absolute ("2026-06-10").
pub fn format_date(
    dt: chrono::DateTime<Utc>,
    relative: bool,
    now: chrono::DateTime<Utc>,
) -> String {
    if !relative {
        return dt.with_timezone(&Local).format("%Y-%m-%d").to_string();
    }
    let secs = now.signed_duration_since(dt).num_seconds().max(0);
    match secs {
        s if s < 60 => "just now".to_string(),
        s if s < 3_600 => format!("{}m ago", s / 60),
        s if s < 86_400 => format!("{}h ago", s / 3_600),
        s if s < 172_800 => "yesterday".to_string(),
        s if s < 604_800 => format!("{}d ago", s / 86_400),
        _ => dt.with_timezone(&Local).format("%Y-%m-%d").to_string(),
    }
}

/// Truncate to `max_chars` Unicode scalar values, appending "…" if truncated.
fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", truncated)
    } else {
        truncated
    }
}

/// The summary as shown in the Detail panel. RSS summaries are HTML, converted to
/// plain text by a real HTML parser (entities, paragraphs, a `<` that opens no tag);
/// Homebrew summaries are plain text written by ma-veille and shown as they are.
/// Either way, control characters other than newlines are dropped: feed text must
/// not send escape sequences to the terminal.
fn summary_text(summary: &str, kind: &SourceKind, width: usize) -> String {
    let text = match kind {
        SourceKind::Rss => html_to_text(summary, width),
        _ => summary.to_string(),
    };
    text.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

/// Lays HTML out at the panel's width: tables and rules are sized to it, where a wide
/// layout would pad every row to the widest cell. When html2text finds the panel too
/// narrow for a table, a wide layout with trailing padding trimmed is the fallback.
fn html_to_text(html: &str, width: usize) -> String {
    let render = |w: usize| {
        html2text::config::with_decorator(html2text::render::TrivialDecorator::new())
            .string_from_read(html.as_bytes(), w)
    };
    render(width.max(20))
        .or_else(|_| {
            render(10_000).map(|t| t.lines().map(str::trim_end).collect::<Vec<_>>().join("\n"))
        })
        .unwrap_or_else(|_| html.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use ratatui::layout::Rect;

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
}
