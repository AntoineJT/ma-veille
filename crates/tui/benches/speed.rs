// SPDX-License-Identifier: GPL-3.0-or-later

//! How much work the TUI does with a large database, in instructions rather than seconds:
//! the count is the same on a busy machine. Linux only, as it runs under valgrind.
//! `.github/workflows/program-sizes.yml` compares it on each pull request.

#![expect(clippy::unwrap_used, reason = "a benchmark that fails is a panic")]
#![expect(
    clippy::disallowed_methods,
    reason = "fills the database as the daemon does, and gungraun reads its own options"
)]

use std::hint::black_box;

use chrono::{DateTime, TimeDelta, Utc};
use gungraun::prelude::*;
use ma_veille_core::db::Db;
use ma_veille_core::look::ThemeMode;
use ma_veille_core::models::{Item, SourceKind};
use ma_veille_tui::app::{App, Reload};
use ma_veille_tui::ui::{self, View};
use ratatui::{Terminal, backend::TestBackend};

const ITEMS: i64 = 10_000;
const SOURCES: i64 = 10;

/// Items of several sources, one in ten about Rust.
fn items() -> Vec<Item> {
    let item = |n: i64| {
        let topic = if n % 10 == 0 { "Rust" } else { "news" };
        let date = DateTime::<Utc>::UNIX_EPOCH + TimeDelta::minutes(n);
        Item {
            id: 0,
            guid: format!("item-{n}"),
            source_name: format!("Source {}", n % SOURCES),
            title: format!("Some {topic} worth reading, number {n}"),
            url: Some(format!("https://example.com/{n}")),
            summary: Some("<p>What it is about, in a <em>few</em> words.</p>".repeat(5)),
            published_at: Some(date),
            fetched_at: date,
            read: false,
            kind: SourceKind::Rss,
        }
    };
    (0..ITEMS).map(item).collect()
}

fn database() -> Db {
    let db = Db::open_in_memory().unwrap();
    db.daemon().insert_items(&items(), "bench");
    db
}

fn app() -> App {
    let mut app = App::new(true, ThemeMode::Dark);
    app.fixed_now = Some(DateTime::UNIX_EPOCH + TimeDelta::minutes(ITEMS));
    app.apply_reload(Reload::read(&database(), true));
    app
}

fn filtered_app() -> App {
    let mut app = app();
    app.filter_text = "rust".to_string();
    app
}

fn screen() -> (App, View, Terminal<TestBackend>) {
    let terminal = Terminal::new(TestBackend::new(140, 40)).unwrap();
    (app(), View::new(true), terminal)
}

#[library_benchmark]
#[bench::items(setup = database)]
fn reload_10000_items(db: Db) -> Db {
    let mut app = App::new(true, ThemeMode::Dark);
    app.apply_reload(Reload::read(&db, true));
    black_box(&app);
    db
}

#[library_benchmark]
#[bench::items(setup = screen)]
fn draw_the_screen(
    (mut app, mut view, mut terminal): (App, View, Terminal<TestBackend>),
) -> (App, View, Terminal<TestBackend>) {
    terminal.draw(|f| ui::draw(f, &mut app, &mut view)).unwrap();
    (app, view, terminal)
}

#[library_benchmark]
#[bench::items(setup = filtered_app)]
fn filter_the_list(app: App) -> App {
    black_box(app.filtered_items());
    app
}

library_benchmark_group!(
    name = tui,
    benchmarks = [reload_10000_items, draw_the_screen, filter_the_list]
);
main!(library_benchmark_groups = tui);
