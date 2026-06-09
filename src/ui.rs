use chrono::Local;
use std::collections::HashMap;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Cell, List, ListItem, Paragraph, Row, Table, Wrap},
};

use crate::app::{App, Focus};
use crate::models::SourceKind;

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();

    // Outer vertical split: main area + status bar
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(area);

    let main_area = vertical[0];
    let status_area = vertical[1];

    // Horizontal split: sources sidebar | items list | detail pane
    let horizontal = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(18),
            Constraint::Percentage(42),
            Constraint::Percentage(40),
        ])
        .split(main_area);

    draw_sources(f, app, horizontal[0]);
    draw_items(f, app, horizontal[1]);
    draw_detail(f, app, horizontal[2]);
    draw_status(f, app, status_area);
}

fn focused_border(focus: Focus, pane_focus: Focus) -> Style {
    if focus == pane_focus {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default()
    }
}

fn draw_sources(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .title(" Sources ")
        .borders(Borders::ALL)
        .border_style(focused_border(app.focus.clone(), Focus::Sources));

    // Single pass over items to compute all counts — O(N) instead of O(N×M).
    let mut total_unread = 0usize;
    let mut counts: HashMap<&str, (usize, usize)> = HashMap::new();
    for item in &app.items {
        let entry = counts.entry(item.source_name.as_str()).or_insert((0, 0));
        entry.1 += 1;
        if !item.read {
            entry.0 += 1;
            total_unread += 1;
        }
    }

    let mut rows: Vec<ListItem> = vec![
        ListItem::new(format!("All ({}/{})", total_unread, app.items.len())),
    ];

    for src in &app.sources {
        let (src_unread, src_total) = counts.get(src.as_str()).copied().unwrap_or((0, 0));
        let label = format!("{} ({}/{})", truncate_chars(src, 13), src_unread, src_total);
        rows.push(ListItem::new(label));
    }

    let list = List::new(rows)
        .block(block)
        .highlight_style(Style::default().bg(Color::DarkGray).add_modifier(Modifier::BOLD))
        .highlight_symbol("> ");

    f.render_stateful_widget(list, area, &mut app.sources_state);
}

fn draw_items(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .title(if app.filtering {
            format!(" Items  / {} ", app.filter_text)
        } else {
            " Items ".to_string()
        })
        .borders(Borders::ALL)
        .border_style(focused_border(app.focus.clone(), Focus::Items));

    // Collect rows without holding a borrow on app (needed for items_state later)
    let rows: Vec<Row> = {
        let filtered = app.filtered_items();
        filtered
            .iter()
            .map(|item| {
                let dot = if !item.read { "●" } else { " " };
                let dot_style = if !item.read {
                    Style::default().fg(Color::Cyan)
                } else {
                    Style::default()
                };
                let title_style = if !item.read {
                    Style::default().add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::DarkGray)
                };
                let date = item
                    .fetched_at
                    .with_timezone(&Local)
                    .format("%Y-%m-%d")
                    .to_string();
                Row::new(vec![
                    Cell::from(Span::styled(dot, dot_style)),
                    Cell::from(Span::styled(item.title.clone(), title_style)),
                    Cell::from(Span::styled(
                        item.source_name.clone(),
                        Style::default().fg(Color::Gray),
                    )),
                    Cell::from(Span::styled(date, Style::default().fg(Color::DarkGray))),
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
        .row_highlight_style(Style::default().bg(Color::DarkGray))
        .highlight_symbol("▶ ");

    f.render_stateful_widget(table, area, &mut app.items_state);
}

fn draw_detail(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .title(" Detail ")
        .borders(Borders::ALL)
        .border_style(focused_border(app.focus.clone(), Focus::Detail));

    let Some(item) = app.selected_item() else {
        f.render_widget(
            Paragraph::new("No item selected").block(block),
            area,
        );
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

    let mut lines: Vec<Line> = vec![
        Line::from(vec![
            Span::styled("Title:  ", Style::default().fg(Color::Gray)),
            Span::styled(item.title.clone(), Style::default().add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::styled("Source: ", Style::default().fg(Color::Gray)),
            Span::raw(format!("{} ({})", item.source_name, kind_label)),
        ]),
        Line::from(vec![
            Span::styled("Date:   ", Style::default().fg(Color::Gray)),
            Span::raw(date),
        ]),
    ];

    if let Some(url) = &item.url {
        lines.push(Line::from(vec![
            Span::styled("URL:    ", Style::default().fg(Color::Gray)),
            Span::styled(url.clone(), Style::default().fg(Color::Blue)),
        ]));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "─".repeat(area.width.saturating_sub(2) as usize),
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(""));

    if let Some(summary) = &item.summary {
        // Strip basic HTML tags for display
        let plain = strip_html(summary);
        for l in plain.lines() {
            lines.push(Line::from(l.to_string()));
        }
    }

    let text = Text::from(lines);
    let para = Paragraph::new(text)
        .block(block)
        .wrap(Wrap { trim: false })
        .scroll((app.detail_scroll, 0));

    f.render_widget(para, area);
}

fn draw_status(f: &mut Frame, app: &mut App, area: Rect) {
    let keys = if app.filtering {
        " [Enter] Confirm  [Esc] Cancel filter "
    } else {
        " [j/k] Navigate  [Tab] Switch  [o] Open  [r] Read  [u] Unread  [/] Filter  [q] Quit"
    };
    let para = Paragraph::new(keys).style(Style::default().bg(Color::DarkGray).fg(Color::White));
    f.render_widget(para, area);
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

fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}
