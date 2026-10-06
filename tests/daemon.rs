// SPDX-License-Identifier: GPL-3.0-or-later

//! End-to-end coverage of the daemon's task wiring.
//!
//! Every test runs the real `ma-veille-daemon` binary with an isolated `HOME`, so
//! `directories` resolves the config, database and Homebrew cache underneath it and
//! nothing touches the developer's own data.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

/// How long to wait for a line to appear on the daemon's stderr.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
/// How long to wait for a feed to be fetched. Generous: it covers FSEvents latency
/// plus the poller's wake-up.
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a daemon must keep running before we call it alive.
const LIVENESS_WINDOW: Duration = Duration::from_secs(3);

const FEED_BODY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel>
  <title>Test Feed</title>
  <item><title>Hello</title><link>https://example.com/1</link><guid>test-1</guid></item>
</channel></rss>"#;

// ── helpers ──────────────────────────────────────────────────────────────────

/// Minimal HTTP server answering every request with `FEED_BODY` and signalling each
/// hit on the returned channel. Returns the port it listens on.
fn spawn_feed_server() -> (u16, Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind feed server");
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();

    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                FEED_BODY.len(),
                FEED_BODY
            );
            let _ = stream.write_all(response.as_bytes());
            if tx.send(()).is_err() {
                break; // test finished
            }
        }
    });

    (port, rx)
}

/// Guarantees the daemon is killed even if an assertion unwinds.
struct Daemon(Child);

impl Daemon {
    /// Drains stderr on a thread, echoing it into the test log, and signals once
    /// `marker` is seen. Draining also keeps the child from blocking on a full pipe.
    fn watch_stderr_for(&mut self, marker: &'static str) -> Receiver<()> {
        let stderr = self.0.stderr.take().expect("piped stderr");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                eprintln!("[daemon] {line}");
                if line.contains(marker) {
                    let _ = tx.send(());
                }
            }
        });
        rx
    }

    fn is_running(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Creates an isolated `HOME` containing `config.toml` with the given body.
fn home_with_config(config: &str) -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("temp home");
    let config_dir = home.path().join("Library/Application Support/ma-veille");
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::write(config_dir.join("config.toml"), config).unwrap();
    home
}

fn config_file(home: &Path) -> std::path::PathBuf {
    home.join("Library/Application Support/ma-veille/config.toml")
}

/// Creates the Homebrew cache layout the brew watcher expects, with empty package
/// lists so nothing is reported as new.
fn fake_brew_cache(home: &Path) {
    let api = home.join("Library/Caches/Homebrew/api");
    std::fs::create_dir_all(&api).unwrap();
    std::fs::write(api.join("formula_names.txt"), "").unwrap();
    std::fs::write(api.join("cask_names.txt"), "").unwrap();
}

fn start_daemon(home: &Path) -> Daemon {
    Daemon(
        Command::new(env!("CARGO_BIN_EXE_ma-veille-daemon"))
            .env("HOME", home)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn daemon"),
    )
}

fn feed_entry(port: u16) -> String {
    format!(
        "\n[[feeds]]\nname    = \"Test\"\nurl     = \"http://127.0.0.1:{port}/feed.xml\"\nenabled = true\n"
    )
}

// ── characterisation ─────────────────────────────────────────────────────────
// These pin behaviour that already worked, so that changes to the daemon's task
// wiring cannot alter it unnoticed.

/// The nominal path: feeds present in `config.toml` at startup are polled.
#[test]
fn daemon_polls_feeds_present_at_startup() {
    let (port, fetched) = spawn_feed_server();
    let home = home_with_config(&format!(
        "[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = false\n{}",
        feed_entry(port)
    ));

    let _daemon = start_daemon(home.path());

    fetched
        .recv_timeout(FETCH_TIMEOUT)
        .expect("daemon never fetched a feed that was configured at startup");
}

/// With nothing to do — no feeds, no brew — the daemon must still stay up, because
/// the config watcher can hand it work at any moment.
#[test]
fn daemon_stays_alive_with_no_feeds_and_brew_disabled() {
    let home = home_with_config("[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = false\n");

    let mut daemon = start_daemon(home.path());
    let started = daemon.watch_stderr_for("Starting ma-veille daemon");
    started
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("daemon never started");

    std::thread::sleep(LIVENESS_WINDOW);
    assert!(
        daemon.is_running(),
        "daemon exited although it should idle waiting for config changes"
    );
}

/// With the brew watcher enabled, both tasks run and neither one ending early may
/// bring the daemon down.
#[test]
fn daemon_stays_alive_with_brew_enabled() {
    let (port, _fetched) = spawn_feed_server();
    let home = home_with_config(&format!(
        "[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = true\n{}",
        feed_entry(port)
    ));
    fake_brew_cache(home.path());

    let mut daemon = start_daemon(home.path());
    let watching = daemon.watch_stderr_for("[brew] Watching");
    watching
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("brew watcher never started");

    std::thread::sleep(LIVENESS_WINDOW);
    assert!(
        daemon.is_running(),
        "daemon exited while both the RSS poller and the brew watcher were running"
    );
}

// ── regression ───────────────────────────────────────────────────────────────

/// Regression: the daemon used to gate spawning the RSS poller on the initial feed
/// list being non-empty. Since `config.toml.example` ships every `[[feeds]]` block
/// commented out, a fresh install started with zero enabled feeds and no poller was
/// ever spawned. The config watcher still reloaded the file and called
/// `Notify::notify_one()`, but nothing was listening — so a feed added afterwards,
/// including through the TUI's `+` modal, was written to `config.toml` and never
/// fetched until the daemon was restarted.
#[test]
fn daemon_polls_a_feed_added_after_starting_with_none() {
    let (port, fetched) = spawn_feed_server();
    // A fresh install: no feeds at all. The long poll interval means any fetch we
    // observe can only have come from the config watcher waking the poller.
    let home = home_with_config("[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = false\n");

    let mut daemon = start_daemon(home.path());
    let watcher_ready = daemon.watch_stderr_for("Watching for config changes");
    watcher_ready
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("daemon never reported its config watcher as ready");

    // Same shape as `config::append_feed`, i.e. what the TUI's `+` modal writes.
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(config_file(home.path()))
        .unwrap();
    write!(f, "{}", feed_entry(port)).unwrap();
    drop(f);

    fetched.recv_timeout(FETCH_TIMEOUT).expect(
        "daemon never fetched the newly added feed — the RSS poller was not running \
         because the daemon started with an empty feed list",
    );
}
