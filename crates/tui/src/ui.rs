// SPDX-License-Identifier: GPL-3.0-or-later

use chrono::{DateTime, TimeZone, Utc};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{
        Block, Borders, Clear, List, ListItem, ListState, Padding, Paragraph, Row, Table,
        TableState, Wrap,
    },
};

use crate::app::{AddFeedField, App, FeedRemoval, FeedsWindow, Focus, SidebarEntry, shown_address};
use crate::theme::Palette;
use ma_veille_core::models::SourceKind;

/// What drawing needs from the terminal and from one frame to the next: the state of the
/// app itself is in [`App`], which knows nothing of the terminal.
pub struct View {
    /// Whether the terminal shows 24-bit color; without it the palette is reduced to
    /// the 256 xterm colors.
    true_color: bool,
    sources: ListState,
    /// The first row the list of items shows.
    first_item_row: usize,
    feeds: TableState,
    pub summary: Option<RenderedSummary>,
}

/// The Detail panel's summary as last converted to text, with what it was converted
/// from: the panel is drawn several times a second, and an HTML summary of 40 KB takes
/// milliseconds to lay out.
pub struct RenderedSummary {
    summary: String,
    width: usize,
    pub text: String,
}

impl View {
    pub fn new(true_color: bool) -> Self {
        Self {
            true_color,
            sources: ListState::default(),
            first_item_row: 0,
            feeds: TableState::default(),
            summary: None,
        }
    }

    /// The colors `app` is drawn with.
    pub fn palette(&self, app: &App) -> Palette {
        let mut palette = Palette::for_terminal(app.look.theme, self.true_color);
        if app.uses_terminal_background() {
            palette.bg = Color::Reset;
        }
        palette
    }
}

pub fn draw(f: &mut Frame, app: &mut App, view: &mut View) {
    let area = f.area();
    let palette = &view.palette(app);
    view.sources.select(Some(app.source_row));
    view.feeds
        .select(app.feeds_window.as_ref().map(|window| window.row));
    paint(f, palette, area);

    // Outer vertical split: main area + status bar
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(area);

    // Horizontal split: sources sidebar | items list | detail pane
    // Sources keeps room for a short name and its counts on a narrow terminal.
    let sources = if area.width < 100 {
        Constraint::Length(18)
    } else {
        Constraint::Percentage(18)
    };
    let horizontal = Layout::horizontal([sources, Constraint::Percentage(42), Constraint::Fill(1)])
        .split(vertical[0]);

    draw_sources(f, app, palette, &mut view.sources, horizontal[0]);
    draw_items(f, app, palette, &mut view.first_item_row, horizontal[1]);
    draw_detail(f, app, palette, &mut view.summary, horizontal[2]);
    draw_status(f, app, palette, vertical[1]);

    if app.show_help {
        draw_help(f, app, palette, area);
    }
    // Above the status bar, which says what its keys did.
    if let Some(window) = &app.feeds_window {
        draw_feeds_window(f, app, palette, window, &mut view.feeds, vertical[0]);
    }
    if app.add_feed.active {
        draw_add_feed(f, app, palette, area);
    }
}

/// Fills `area` with the palette's background and text color, which every widget drawn
/// on top keeps unless it sets its own: the terminal's background shows only when the
/// palette asks for it, its text color never.
fn paint(f: &mut Frame, palette: &Palette, area: Rect) {
    let base = Style::default().bg(palette.bg).fg(palette.fg);
    f.render_widget(Block::default().style(base), area);
}

/// A focused panel's title takes the accent of its border; an unfocused one stays in
/// the text color, the border being drawn in a color too faint for text.
fn title_style(app: &App, palette: &Palette, pane: Focus) -> Style {
    if app.focus == pane {
        Style::default().fg(palette.focused_border)
    } else {
        Style::default().fg(palette.fg)
    }
}

fn border_style(app: &App, palette: &Palette, pane: Focus) -> Style {
    if app.focus == pane {
        Style::default().fg(palette.focused_border)
    } else {
        Style::default().fg(palette.border_fg)
    }
}

/// Marks the selected row of the Sources panel.
const HIGHLIGHT_SYMBOL: &str = "> ";

fn draw_sources(f: &mut Frame, app: &App, palette: &Palette, state: &mut ListState, area: Rect) {
    let block = Block::default()
        .title(" Sources ")
        .borders(Borders::ALL)
        .border_style(border_style(app, palette, Focus::Sources))
        .title_style(title_style(app, palette, Focus::Sources));

    // Counted by the database over every item: the loaded list lacks the read ones
    // when they are hidden.
    let counts = &app.source_counts;
    let (total_unread, total) = counts
        .values()
        .fold((0, 0), |(u, t), &(su, st)| (u + su, t + st));

    let section_style = Style::default().fg(palette.section_fg);
    let brew_style = Style::default().fg(palette.brew_fg);
    let hidden_style = Style::default().fg(palette.read_fg);
    let active_style = Style::default()
        .fg(palette.focused_border)
        .add_modifier(Modifier::BOLD);
    let highlight_style = Style::default()
        .fg(palette.unread_dot)
        .add_modifier(Modifier::BOLD);

    let is_active = |name: &str| -> bool { app.source_filter.as_deref() == Some(name) };

    // Priority: new-items highlight > active filter > hidden > default
    let source_style = |name: &str, default: Style| -> Style {
        if app.is_highlighted(name) {
            highlight_style
        } else if is_active(name) {
            active_style
        } else if app.hidden_sources.contains(name) {
            hidden_style
        } else {
            default
        }
    };

    // The name of a source is what gives way when the panel is narrow, not its counts.
    let row_width = usize::from(block.inner(area).width).saturating_sub(HIGHLIGHT_SYMBOL.len());
    let source_label = |name: &str, icon: &str| -> String {
        let state = if is_active(name) {
            "► "
        } else if app.hidden_sources.contains(name) {
            "· "
        } else {
            ""
        };
        let (unread, total) = counts.get(name).copied().unwrap_or((0, 0));
        let counts = format!(" ({unread}/{total})");
        let around = state.chars().count() + icon.chars().count() + counts.len();
        let name = truncate_chars(name, row_width.saturating_sub(around));
        format!("{state}{icon}{name}{counts}")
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
                let label = source_label(name, "");
                ListItem::new(Span::styled(label, source_style(name, Style::default())))
            }
            SidebarEntry::Builtin(name) => {
                let label = source_label(name, "⌘ ");
                ListItem::new(Span::styled(label, source_style(name, brew_style)))
            }
        })
        .collect();

    let list = List::new(rows)
        .block(block)
        .highlight_style(
            Style::default()
                .bg(palette.highlight_bg)
                .fg(palette.highlight_fg)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol(HIGHLIGHT_SYMBOL);

    f.render_stateful_widget(list, area, state);
}

/// The source column of the list gives way to the title, down to nothing.
const SOURCE_WIDTH: u16 = 16;
const MIN_SOURCE_WIDTH: u16 = 8;
const MIN_TITLE_WIDTH: u16 = 20;
/// The longest date, such as 2026-06-10.
const DATE_WIDTH: u16 = 10;

fn draw_items(f: &mut Frame, app: &App, palette: &Palette, first_row: &mut usize, area: Rect) {
    let mut title = " Items ".to_string();
    if !app.show_read {
        title.push_str("(unread) ");
    }
    if app.filtering || !app.filter_text.is_empty() {
        title.push_str(&format!(" / {} ", app.filter_text));
    }
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(border_style(app, palette, Focus::Items))
        .title_style(title_style(app, palette, Focus::Items));

    let unread_dot_color = palette.unread_dot;
    let read_fg = palette.read_fg;
    let source_fg = palette.source_fg;
    let date_fg = palette.date_fg;
    let brew_fg = palette.brew_fg;

    // Only the rows on the screen are built: there can be tens of thousands of items.
    let items = app.filtered_items();
    let height = usize::from(block.inner(area).height).max(1);
    let selected = app.item_row.min(items.len().saturating_sub(1));
    let first = (*first_row)
        .min(items.len().saturating_sub(height))
        .clamp((selected + 1).saturating_sub(height), selected);
    *first_row = first;
    let mut state = TableState::new().with_selected(selected - first);

    // The highlight symbol, the dot, the date and the spaces between the columns.
    let title_width = block.inner(area).width.saturating_sub(6 + DATE_WIDTH);
    // The Detail panel names the source too: the title matters more.
    let source_width = title_width
        .saturating_sub(MIN_TITLE_WIDTH + 1)
        .min(SOURCE_WIDTH);
    let shows_source = source_width >= MIN_SOURCE_WIDTH;

    let rows: Vec<Row> = items
        .iter()
        .skip(first)
        .take(height)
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
            let source = shows_source
                .then(|| Span::styled(item.source_name.clone(), Style::default().fg(src_color)));
            let cells = [
                Span::styled(dot, dot_style),
                Span::styled(item.title.clone(), title_style),
            ];
            let date = format_date(app.local(item.fetched_at), app.relative_dates, app.now());
            let date = Span::styled(date, Style::default().fg(date_fg));
            Row::new(cells.into_iter().chain(source).chain([date]))
        })
        .collect();

    let source = shows_source.then_some(Constraint::Length(source_width));
    let widths = [Constraint::Length(2), Constraint::Fill(1)]
        .into_iter()
        .chain(source)
        .chain([Constraint::Length(DATE_WIDTH)]);

    let table = Table::new(rows, widths)
        .block(block)
        .row_highlight_style(
            Style::default()
                .bg(palette.highlight_bg)
                .fg(palette.highlight_fg),
        )
        .highlight_symbol("▶ ");

    f.render_stateful_widget(table, area, &mut state);
}

fn draw_detail(
    f: &mut Frame,
    app: &mut App,
    palette: &Palette,
    cache: &mut Option<RenderedSummary>,
    area: Rect,
) {
    let block = Block::default()
        .title(" Detail ")
        .borders(Borders::ALL)
        .border_style(border_style(app, palette, Focus::Detail))
        .title_style(title_style(app, palette, Focus::Detail));

    let Some(item) = app.selected_item() else {
        f.render_widget(Paragraph::new("No item selected").block(block), area);
        return;
    };

    let kind_label = match item.kind {
        SourceKind::Rss => "RSS",
        SourceKind::Brew => "Homebrew",
    };

    let label_style = Style::default().fg(palette.source_fg);
    let url_style = Style::default().fg(palette.url_fg);
    let divider_style = Style::default().fg(palette.section_fg);

    let date = |label, date| {
        let date = app.local(date).format("%Y-%m-%d %H:%M").to_string();
        Line::from(vec![Span::styled(label, label_style), Span::raw(date)])
    };
    let mut lines: Vec<Line> = vec![
        Line::from(vec![
            Span::styled("Title:     ", label_style),
            Span::styled(
                item.title.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("Source:    ", label_style),
            Span::raw(format!("{} ({})", item.source_name, kind_label)),
        ]),
    ];
    lines.extend(item.published_at.map(|at| date("Published: ", at)));
    lines.push(date("Fetched:   ", item.fetched_at));

    if let Some(url) = &item.url {
        lines.push(Line::from(vec![
            Span::styled("URL:       ", label_style),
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
        let rendered = match cache.take() {
            Some(c) if c.width == width && c.summary == *summary => c,
            _ => RenderedSummary {
                summary: summary.clone(),
                width,
                text: summary_text(summary, &item.kind, width),
            },
        };
        let plain = &cache.insert(rendered).text;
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

fn draw_status(f: &mut Frame, app: &App, palette: &Palette, area: Rect) {
    let keys = if let Some(message) = app.message() {
        format!(" {message}")
    } else if app.filtering {
        " [Enter] Confirm  [Esc] Cancel filter ".to_string()
    } else {
        let theme = format!("[T] Theme ({})", app.look.theme.name());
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
            (5, "[f] Manage feeds"),
            (3, "[/] Filter"),
            (9, &theme),
            (10, &dates),
            (0, "[?] Help"),
            (0, "[q] Quit"),
        ];
        fit_hints(&hints, area.width as usize)
    };
    let para =
        Paragraph::new(keys).style(Style::default().bg(palette.status_bg).fg(palette.status_fg));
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

fn draw_help(f: &mut Frame, app: &mut App, palette: &Palette, area: Rect) {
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
        Line::from(""),
        Line::from(Span::styled(
            "  Feeds",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from("  f             Manage your feeds"),
        Line::from("  +             Add a new feed"),
        Line::from("  x / p         Remove / pause (Feeds window)"),
        Line::from("  Space         Also delete its items"),
        Line::from(""),
        Line::from(Span::styled(
            "  Display",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from("  d             Toggle relative/absolute dates"),
        Line::from("  /             Text filter  [Esc] to clear"),
        Line::from(format!(
            "  T             Cycle theme (current: {})",
            app.look.theme.name()
        )),
        Line::from(format!(
            "  b             Terminal's background ({})",
            if app.uses_terminal_background() {
                "on"
            } else {
                "off"
            }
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
    let popup_area = area.centered(Constraint::Length(width), Constraint::Length(height));

    // On a terminal shorter than the help, it scrolls. The offset is clamped here,
    // where the visible height is known, so a key press past the end has no effect.
    let visible = popup_area.height.saturating_sub(2);
    let max_scroll = (lines.len() as u16).saturating_sub(visible);
    app.help_scroll = app.help_scroll.min(max_scroll);

    let mut block = Block::default()
        .title(format!(" Help — ma-veille {} ", env!("CARGO_PKG_VERSION")))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette.focused_border));
    if max_scroll > 0 {
        let hint = match (app.help_scroll > 0, app.help_scroll < max_scroll) {
            (false, _) => " ↓ more  j/k ↑↓ ",
            (true, true) => " ↑↓ more  j/k ↑↓ ",
            (true, false) => " ↑ more  j/k ↑↓ ",
        };
        block = block.title_bottom(Line::from(hint).right_aligned());
    }

    f.render_widget(Clear, popup_area);
    paint(f, palette, popup_area);
    f.render_widget(
        Paragraph::new(Text::from(lines))
            .block(block)
            .scroll((app.help_scroll, 0)),
        popup_area,
    );
}

fn draw_feeds_window(
    f: &mut Frame,
    app: &App,
    palette: &Palette,
    window: &FeedsWindow,
    state: &mut TableState,
    area: Rect,
) {
    const NAME_WIDTH: u16 = 22;
    const UNREAD_WIDTH: u16 = 10;
    const PAUSED: &str = "paused  ";
    let feeds = app.feeds();
    // Around the feeds: the borders, the column titles, a blank line and the keys.
    let height = u16::try_from(feeds.len().max(3)).unwrap_or(u16::MAX);
    let popup_area = area.centered(
        Constraint::Length(84),
        Constraint::Length(height.saturating_add(5)),
    );
    let block = Block::default()
        .title(format!(" Feeds ({}) ", feeds.len()))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette.focused_border));
    let [list, _, keys] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(block.inner(popup_area));

    f.render_widget(Clear, popup_area);
    paint(f, palette, popup_area);
    f.render_widget(block, popup_area);

    let dim = Style::default().fg(palette.section_fg);
    let hints: &[(u8, &str)] = if feeds.is_empty() {
        let text = "\n  No feeds yet. Press + and paste the address of an RSS or Atom feed.";
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), list);
        &[(0, "[+] Add"), (0, "[Esc] Close")]
    } else {
        let address_width = list.width.saturating_sub(NAME_WIDTH + UNREAD_WIDTH + 4);
        let rows = feeds.iter().map(|feed| {
            let (unread, total) = app.source_counts.get(&feed.name).copied().unwrap_or((0, 0));
            let paused = if feed.enabled { "" } else { PAUSED };
            let address = shown_address(&feed.url);
            let width = usize::from(address_width).saturating_sub(paused.len());
            let row = Row::new([
                Line::from(truncate_chars(&feed.name, usize::from(NAME_WIDTH))),
                Line::from(format!("{unread}/{total}")),
                Line::from(vec![
                    Span::styled(paused, Style::default().fg(palette.unread_dot)),
                    Span::styled(
                        truncate_chars(&address, width),
                        Style::default().fg(palette.url_fg),
                    ),
                ]),
            ]);
            if feed.enabled { row } else { row.style(dim) }
        });
        let widths = [
            Constraint::Length(NAME_WIDTH),
            Constraint::Length(UNREAD_WIDTH),
            Constraint::Fill(1),
        ];
        let table = Table::new(rows, widths)
            .header(Row::new(["Name", "Unread", "Address"]).style(dim))
            .row_highlight_style(
                Style::default()
                    .bg(palette.highlight_bg)
                    .fg(palette.highlight_fg),
            )
            .highlight_symbol("▶ ");
        f.render_stateful_widget(table, list, state);
        &[
            (2, "[+] Add"),
            (1, "[x] Remove"),
            (3, "[p] Pause / resume"),
            (4, "[Enter] Show items"),
            (0, "[Esc] Close"),
        ]
    };
    let hints = fit_hints(hints, keys.width.into());
    f.render_widget(Paragraph::new(hints).style(dim), keys);
    if let Some(removal) = &window.removal {
        draw_feed_removal(f, palette, removal, area);
    }
}

fn draw_feed_removal(f: &mut Frame, palette: &Palette, removal: &FeedRemoval, area: Rect) {
    let dim = Style::default().fg(palette.section_fg);
    let name = truncate_chars(&removal.feed.name, 28);
    let mut lines = vec![
        Line::from(""),
        Line::from(format!("  Remove {name} from your feeds?"))
            .style(Style::default().add_modifier(Modifier::BOLD)),
        Line::from(""),
    ];
    let keys = if removal.items == 0 {
        "  [Enter] remove  [Esc] cancel"
    } else {
        let check = if removal.delete_items { "x" } else { " " };
        let items = match removal.items {
            1 => "its item".to_string(),
            n => format!("its {n} items"),
        };
        lines.extend([
            Line::from(format!("  [{check}] Also delete {items}")),
            Line::from("      Otherwise hidden until you add it again").style(dim),
            Line::from(""),
        ]);
        "  [Space] check  [Enter] remove  [Esc] cancel"
    };
    lines.push(Line::from(keys).style(dim));

    let popup_area = area.centered(
        Constraint::Length(56),
        Constraint::Length(lines.len() as u16 + 2),
    );
    let block = Block::default()
        .title(" Remove Feed ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette.unread_dot));
    f.render_widget(Clear, popup_area);
    paint(f, palette, popup_area);
    f.render_widget(Paragraph::new(lines).block(block), popup_area);
}

fn draw_add_feed(f: &mut Frame, app: &App, palette: &Palette, area: Rect) {
    let s = &app.add_feed;
    let url_active = s.field == AddFeedField::Url;
    let active_style = Style::default()
        .fg(palette.focused_border)
        .add_modifier(Modifier::BOLD);
    let inactive_style = Style::default().fg(palette.read_fg);

    // Modal inner width = 56 - 2 borders - 2 of padding = 52. Label = 5 chars. Cursor = 1
    // char. Max text visible = 52 - 5 - 1 = 46 chars. Truncate from the left so the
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
                "URL  ",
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
                "Name ",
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
            format!("⚠ {err}"),
            Style::default().fg(palette.unread_dot),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "[Tab] switch field  [Enter] confirm  [Esc] cancel",
            Style::default().fg(palette.section_fg),
        )));
    }

    let block = Block::default()
        .title(" Add Feed ")
        .borders(Borders::ALL)
        .padding(Padding::left(2))
        .border_style(Style::default().fg(palette.focused_border));
    // An error can take several lines. line_count includes the borders.
    let modal = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false });
    let popup_area = area.centered(
        Constraint::Length(56),
        Constraint::Length(modal.line_count(52) as u16),
    );

    f.render_widget(Clear, popup_area);
    paint(f, palette, popup_area);
    f.render_widget(modal, popup_area);
}

/// Format a date as relative to `now` ("2h ago") or absolute ("2026-06-10").
pub fn format_date<Tz: TimeZone>(dt: DateTime<Tz>, relative: bool, now: DateTime<Utc>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    if !relative {
        return dt.format("%Y-%m-%d").to_string();
    }
    let age = now.signed_duration_since(&dt);
    if age.num_minutes() < 1 {
        return "just now".to_string();
    }
    if age.num_hours() < 1 {
        return format!("{}m ago", age.num_minutes());
    }
    if age.num_days() < 1 {
        return format!("{}h ago", age.num_hours());
    }
    let today = now.with_timezone(&dt.timezone()).date_naive();
    match (today - dt.date_naive()).num_days() {
        ..=1 => "yesterday".to_string(),
        days @ 2..=6 => format!("{days}d ago"),
        _ => dt.format("%Y-%m-%d").to_string(),
    }
}

/// At most `max_chars` characters of `s`, the last one "…" when some are left out.
fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let kept = s.chars().take(max_chars.saturating_sub(1));
    kept.chain(['…']).collect()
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
#[path = "ui_tests.rs"]
mod tests;
