// SPDX-License-Identifier: GPL-3.0-or-later

#![expect(
    clippy::unwrap_used,
    clippy::print_stdout,
    reason = "a developer tool: a failure is a panic with its message, and it prints the files it writes"
)]

//! Draws the README screenshots, one SVG per theme, from the TUI's own render buffer
//! and sample data, so no one's own feeds end up in the README.
//!
//! ```sh
//! cargo run --example screenshots            # write docs/assets/screenshots/*.svg
//! cargo run --example screenshots -- --check # fail if they no longer match the TUI
//! ```
//!
//! The output is deterministic: items have fixed dates, relative dates count from a
//! fixed "now", and the rest is shown in UTC, so `--check` gives the same answer on
//! any machine and on any day.

use std::fmt::Write as _;
use std::path::PathBuf;

use chrono::{TimeZone, Utc};
use ma_veille::shared::db::Db;
use ma_veille::shared::models::{Item, SourceKind};
use ma_veille::tui::app::{App, Reload};
use ma_veille::tui::theme::ThemeMode;
use ma_veille::tui::ui;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use ratatui::{Terminal, backend::TestBackend};

const WIDTH: u16 = 140;
const HEIGHT: u16 = 20;

fn main() {
    // Absolute dates (older items, the Detail header) are formatted in local time.
    // SAFETY: set before any other thread exists and before anything reads the
    // environment.
    #[expect(unsafe_code, reason = "set_var is unsafe since Rust 2024; see SAFETY")]
    unsafe {
        std::env::set_var("TZ", "UTC")
    };

    let check = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--check") => true,
        Some(other) => {
            eprintln!("unknown argument {other:?}; usage: screenshots [--check]");
            std::process::exit(2);
        }
    };

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/assets/screenshots");
    let db = sample_db();
    let mut stale = Vec::new();
    for theme in ThemeMode::ALL {
        let svg = to_svg(&draw(&db, theme));
        let path = dir.join(format!("ma-veille-{}.svg", theme.name()));
        if check {
            if std::fs::read_to_string(&path).ok().as_deref() != Some(svg.as_str()) {
                stale.push(path);
            }
        } else {
            std::fs::write(&path, svg).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            println!("{}", path.display());
        }
    }
    if !stale.is_empty() {
        for path in &stale {
            eprintln!("stale: {}", path.display());
        }
        eprintln!("The TUI no longer draws these screenshots: cargo run --example screenshots");
        std::process::exit(1);
    }
}

fn draw(db: &Db, theme: ThemeMode) -> Buffer {
    let mut app = App::new(true, theme);
    app.fixed_now = Some(Utc.with_ymd_and_hms(2026, 12, 18, 10, 0, 0).unwrap());
    app.apply_reload(Reload::read(db, app.show_read));
    let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
    terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
    terminal.backend().buffer().clone()
}

fn sample_db() -> Db {
    let db = Db::open_in_memory().unwrap();
    let at = |day: u32, hour: u32| Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap();
    let item = |guid: &str,
                source: &str,
                kind: SourceKind,
                title: &str,
                url: &str,
                summary: &str,
                day,
                hour| Item {
        guid: guid.into(),
        source_name: source.into(),
        title: title.into(),
        url: Some(url.into()),
        summary: Some(summary.into()),
        published_at: Some(at(day, hour)),
        fetched_at: at(day, hour),
        kind,
        id: 0,
        read: false,
    };
    let items = [
        item(
            "r1",
            "This Week in Rust",
            SourceKind::Rss,
            "This Week in Rust 580",
            "https://this-week-in-rust.org/blog/2026/12/17/this-week-in-rust-580/",
            "<p>Hello and welcome to another issue of <em>This Week in Rust</em>! Rust is a programming language empowering everyone to build reliable and efficient software.</p><h2>Updates from Rust Community</h2><ul><li>Announcing Rust 1.92.0</li><li>Crate of the week: ratatui</li><li>Call for testing: the new trait solver</li></ul>",
            18,
            9,
        ),
        item(
            "h1",
            "Homebrew",
            SourceKind::Brew,
            "New formula: uv",
            "https://formulae.brew.sh/formula/uv",
            "Extremely fast Python package installer and resolver, written in Rust\nVersion: 0.9.18\nLicense: Apache-2.0 OR MIT\nHomepage: https://docs.astral.sh/uv/",
            18,
            8,
        ),
        item(
            "l1",
            "Lobsters",
            SourceKind::Rss,
            "Writing a TUI that stays out of your way",
            "https://lobste.rs/s/abc123",
            "<p>Notes on keyboard-first interfaces.</p>",
            18,
            7,
        ),
        item(
            "h2",
            "Homebrew",
            SourceKind::Brew,
            "New cask: ghostty",
            "https://formulae.brew.sh/cask/ghostty",
            "Terminal emulator that uses platform-native UI and GPU acceleration\nVersion: 1.2.3",
            18,
            6,
        ),
        item(
            "g1",
            "ratatui releases",
            SourceKind::Rss,
            "v0.30.0",
            "https://github.com/ratatui/ratatui/releases/tag/v0.30.0",
            "<p>Modular workspace, no_std support.</p>",
            18,
            0,
        ),
        item(
            "hn1",
            "Hacker News",
            SourceKind::Rss,
            "Show HN: An offline-first feed reader",
            "https://news.ycombinator.com/item?id=1",
            "<p>Comments</p>",
            17,
            19,
        ),
        item(
            "l2",
            "Lobsters",
            SourceKind::Rss,
            "SQLite as an application file format",
            "https://lobste.rs/s/def456",
            "<p>Discussion</p>",
            16,
            22,
        ),
        item(
            "hn2",
            "Hacker News",
            SourceKind::Rss,
            "Ask HN: How do you keep up with tech news?",
            "https://news.ycombinator.com/item?id=2",
            "<p>Comments</p>",
            16,
            10,
        ),
        item(
            "r2",
            "This Week in Rust",
            SourceKind::Rss,
            "This Week in Rust 579",
            "https://this-week-in-rust.org/blog/2026/12/10/this-week-in-rust-579/",
            "<p>Older issue.</p>",
            11,
            9,
        ),
    ];
    for item in &items {
        db.insert_item_if_new(item).unwrap();
    }
    for item in db.load_items(true).unwrap() {
        if ["r2", "hn2", "l2"].contains(&item.guid.as_str()) {
            db.mark_read(item.id, true).unwrap();
        }
    }
    db
}

// ── SVG ───────────────────────────────────────────────────────────────────────

const CELL_W: f64 = 8.4;
const CELL_H: f64 = 18.0;
const FONT_SIZE: u32 = 14;
const PAD: f64 = 14.0;
/// Height of the window's title bar, with its three buttons.
const BAR: f64 = 28.0;
const FONT: &str = "Menlo, Consolas, 'DejaVu Sans Mono', monospace";

fn hex(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        // Every theme paints every cell (a TUI test checks it).
        other => panic!("{other:?}: screenshots expect RGB colors only"),
    }
}

/// A cell's text and background colors, with REVERSED applied.
fn colors(buffer: &Buffer, x: u16, y: u16) -> (String, String, Modifier) {
    let cell = &buffer[(x, y)];
    let (fg, bg) = if cell.modifier.contains(Modifier::REVERSED) {
        (cell.bg, cell.fg)
    } else {
        (cell.fg, cell.bg)
    };
    (hex(fg), hex(bg), cell.modifier)
}

/// The frame as a terminal window. Runs of cells sharing a background become one rect,
/// runs sharing a text style one `<text>` with a position per glyph: viewers draw no
/// seams between cells, and a fallback font cannot shift the borders.
fn to_svg(buffer: &Buffer) -> String {
    let area = buffer.area;
    let (w, h) = (
        area.width as f64 * CELL_W + 2.0 * PAD,
        area.height as f64 * CELL_H + 2.0 * PAD + BAR,
    );
    let (_, background, _) = colors(buffer, 0, 0);
    let mut svg = String::new();
    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.0}" height="{h:.0}" viewBox="0 0 {w:.1} {h:.1}">"#
    );
    let _ = writeln!(
        svg,
        r##"<rect x="0.5" y="0.5" width="{:.1}" height="{:.1}" rx="10" fill="{background}" stroke="#888" stroke-opacity="0.35"/>"##,
        w - 1.0,
        h - 1.0
    );
    for (i, button) in ["#ff5f57", "#febc2e", "#28c840"].iter().enumerate() {
        let _ = writeln!(
            svg,
            r#"<circle cx="{}" cy="{}" r="6" fill="{button}"/>"#,
            PAD + 6.0 + 20.0 * i as f64,
            BAR / 2.0 + 4.0
        );
    }

    let mut rects = String::new();
    let mut texts = String::new();
    for y in 0..area.height {
        let top = PAD + BAR + y as f64 * CELL_H;
        let mut x = 0;
        while x < area.width {
            let (_, bg, _) = colors(buffer, x, y);
            let start = x;
            while x < area.width && colors(buffer, x, y).1 == bg {
                x += 1;
            }
            if bg != background {
                let _ = writeln!(
                    rects,
                    r#"<rect x="{:.1}" y="{top}" width="{:.1}" height="{CELL_H}" fill="{bg}"/>"#,
                    PAD + start as f64 * CELL_W,
                    (x - start) as f64 * CELL_W
                );
            }
        }
        let mut x = 0;
        while x < area.width {
            if buffer[(x, y)].symbol().trim().is_empty() {
                x += 1;
                continue;
            }
            let (fg, _, modifier) = colors(buffer, x, y);
            let style = modifier & (Modifier::BOLD | Modifier::DIM);
            let (mut glyphs, mut xs) = (String::new(), Vec::new());
            while x < area.width {
                let (fg2, _, modifier2) = colors(buffer, x, y);
                let symbol = buffer[(x, y)].symbol();
                // A run goes on over single spaces, stops at two in a row.
                let blank = symbol.trim().is_empty();
                let next_blank =
                    x + 1 >= area.width || buffer[(x + 1, y)].symbol().trim().is_empty();
                if (blank && next_blank)
                    || fg2 != fg
                    || modifier2 & (Modifier::BOLD | Modifier::DIM) != style
                {
                    break;
                }
                glyphs.push_str(symbol);
                xs.push(format!("{:.1}", PAD + x as f64 * CELL_W));
                x += 1;
            }
            let weight = if style.contains(Modifier::BOLD) {
                r#" font-weight="bold""#
            } else {
                ""
            };
            let dim = if style.contains(Modifier::DIM) {
                r#" opacity="0.6""#
            } else {
                ""
            };
            let _ = writeln!(
                texts,
                r#"<text x="{}" y="{}" fill="{fg}"{weight}{dim} xml:space="preserve">{}</text>"#,
                xs.join(" "),
                top + CELL_H - 5.0,
                escape(&glyphs)
            );
        }
    }
    let _ = write!(
        svg,
        "<g shape-rendering=\"crispEdges\">\n{rects}</g>\n<g font-family=\"{FONT}\" font-size=\"{FONT_SIZE}\">\n{texts}</g>\n</svg>\n"
    );
    svg
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
