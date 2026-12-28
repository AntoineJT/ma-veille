// SPDX-License-Identifier: GPL-3.0-or-later

//! End-to-end coverage of the daemon's task wiring.
//!
//! Every test runs the real `ma-veille-daemon` binary with an isolated `HOME`, so
//! `directories` resolves the config, database and Homebrew cache underneath it and
//! nothing touches the developer's own data.
//!
//! Windows gives these folders through its API, whatever the environment says. There the
//! tests use the real ones, so they are ignored by default and run in the CI only, on a
//! machine thrown away afterwards: one at a time, each deleting what it made (`Home`).

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a panic here is a failed test"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, MutexGuard, PoisonError};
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

/// Serves `FEED_BODY`: see [`spawn_server`].
fn spawn_feed_server() -> (u16, Receiver<String>) {
    spawn_server("200 OK", FEED_BODY)
}

/// HTTP server answering every request with `status` and `body`, and sending each
/// request's text (request line and headers) on the returned channel.
fn spawn_server(status: &'static str, body: &'static str) -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind server");
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            if tx
                .send(String::from_utf8_lossy(&buf[..n]).into_owned())
                .is_err()
            {
                break;
            }
        }
    });
    (port, rx)
}

/// Guarantees the daemon is killed even if an assertion unwinds.
struct Daemon(Child);

impl Daemon {
    /// Drains stderr on a thread, echoing it into the test log, and sends each
    /// line that contains `marker`. Draining also keeps the child from blocking on a full pipe.
    fn watch_stderr_for(&mut self, marker: &'static str) -> Receiver<String> {
        let stderr = self.0.stderr.take().expect("piped stderr");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                eprintln!("[daemon] {line}");
                if line.contains(marker) {
                    let _ = tx.send(line);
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

/// Where the daemon looks for its config under `home`: `directories`' convention for
/// the OS, which `start_daemon` keeps from being moved elsewhere by `XDG_*`.
fn config_dir(home: &Path) -> std::path::PathBuf {
    if cfg!(windows) {
        windows_folder("APPDATA").join("config")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/ma-veille")
    } else {
        home.join(".config/ma-veille")
    }
}

/// ma-veille's own folder in the one Windows names `variable`.
fn windows_folder(variable: &str) -> std::path::PathBuf {
    let parent = std::env::var_os(variable).expect("a variable Windows always sets");
    Path::new(&parent).join("ma-veille")
}

/// The user's folder the daemon runs with: a temporary one, except on Windows, where it is
/// the real one, held by one test at a time and emptied of ma-veille's folders at the end.
struct Home {
    dir: tempfile::TempDir,
    _alone: Option<MutexGuard<'static, ()>>,
}

const WINDOWS_FOLDERS: [&str; 2] = ["APPDATA", "LOCALAPPDATA"];

impl Home {
    fn new() -> Self {
        static REAL_FOLDERS: Mutex<()> = Mutex::new(());
        let alone = cfg!(windows).then(|| {
            // A failed test must not fail the next ones.
            let alone = REAL_FOLDERS.lock().unwrap_or_else(PoisonError::into_inner);
            assert!(
                std::env::var_os("GITHUB_ACTIONS").is_some(),
                "this test uses and deletes the real ma-veille folders: it runs in the CI only"
            );
            for folder in WINDOWS_FOLDERS.map(windows_folder) {
                assert!(!folder.exists(), "{} already exists", folder.display());
            }
            alone
        });
        Self {
            dir: tempfile::tempdir().expect("temp home"),
            _alone: alone,
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        // `_alone` is set only once the folders were seen not to exist.
        if self._alone.is_some() {
            for folder in WINDOWS_FOLDERS.map(windows_folder) {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
    }
}

/// Homebrew's API cache under `home`, as `directories` finds it.
#[cfg(unix)]
fn brew_api_dir(home: &Path) -> std::path::PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Caches/Homebrew/api")
    } else {
        home.join(".cache/Homebrew/api")
    }
}

/// Creates a [`Home`] containing `config.toml` with the given body.
fn home_with_config(config: &str) -> Home {
    let home = Home::new();
    let config_dir = config_dir(home.path());
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::write(config_dir.join("config.toml"), config).unwrap();
    home
}

fn config_file(home: &Path) -> std::path::PathBuf {
    config_dir(home).join("config.toml")
}

/// Creates the Homebrew cache layout the brew watcher expects, with empty package
/// lists so nothing is reported as new.
#[cfg(unix)]
fn fake_brew_cache(home: &Path) {
    let api = brew_api_dir(home);
    std::fs::create_dir_all(&api).unwrap();
    std::fs::write(api.join("formula_names.txt"), "").unwrap();
    std::fs::write(api.join("cask_names.txt"), "").unwrap();
}

fn start_daemon(home: &Path) -> Daemon {
    start_daemon_with(home, &[])
}

fn start_daemon_with(home: &Path, options: &[&str]) -> Daemon {
    start(daemon_command(home).args(options))
}

fn start(command: &mut Command) -> Daemon {
    Daemon(command.spawn().expect("spawn daemon"))
}

fn daemon_command(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ma-veille-daemon"));
    command
        .env("HOME", home)
        // On Linux these would place the config, the database and the cache
        // outside the temporary HOME (a CI runner sets XDG_CONFIG_HOME).
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        .env_remove("HOMEBREW_CACHE")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    command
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
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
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
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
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
#[cfg(unix)]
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
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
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

/// Regression: started without `config.toml` — the normal state after `brew install`,
/// which creates none — the config watcher fell back to watching the whole data
/// directory and reacted to any event in it. The database lives there too, so every
/// write to it (an item marked read in the TUI, a fetched item, a Homebrew insert)
/// woke the poller into fetching every feed, whatever `poll_interval_secs` said —
/// and since storing what it fetched is such a write, it never stopped.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn daemon_ignores_other_files_next_to_a_config_created_after_start() {
    let (port, fetched) = spawn_feed_server();
    let tmp = Home::new();
    // Canonical, as a real HOME is: FSEvents reports /private/var/… for the temp dir's
    // /var/… path, and a directory watched through the symlink would see no event.
    let home = tmp.path().canonicalize().unwrap();
    let config_dir = config_dir(&home);
    std::fs::create_dir_all(&config_dir).unwrap();
    // Without a config file the brew watcher is on, and it needs Homebrew's cache.
    #[cfg(unix)]
    fake_brew_cache(&home);

    let mut daemon = start_daemon(&home);
    let watcher_ready = daemon.watch_stderr_for("Watching for config changes");
    watcher_ready
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("daemon never reported its config watcher as ready");

    // What the TUI's `+` modal does on a machine with no config yet.
    std::fs::write(
        config_file(&home),
        format!(
            "[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = false\n{}",
            feed_entry(port)
        ),
    )
    .unwrap();
    fetched
        .recv_timeout(FETCH_TIMEOUT)
        .expect("daemon never fetched the feed added to a config created after start");

    // Let the fetches caused by that change settle, within a bound: the bug made them
    // endless, each fetch writing the database and so waking the poller again.
    let settle_until = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < settle_until {
        let _ = fetched.recv_timeout(Duration::from_millis(200));
    }
    assert!(
        fetched.recv_timeout(Duration::from_secs(3)).is_err(),
        "the daemon kept fetching every feed although the config no longer changed"
    );

    // A write to another file of the directory, as the TUI marking an item read does.
    std::fs::write(config_dir.join("unrelated.db"), "x").unwrap();
    assert!(
        fetched.recv_timeout(Duration::from_secs(3)).is_err(),
        "a write to another file next to config.toml made the daemon fetch every feed"
    );
}

/// A `config.toml` that is a symlink to a file with another name — a dotfiles setup —
/// must still be reloaded: FSEvents reports the edit at the target's path, so a filter
/// on the file name `config.toml` would drop it.
#[test]
#[cfg(unix)]
fn daemon_reloads_a_symlinked_config() {
    let (port, fetched) = spawn_feed_server();
    let tmp = Home::new();
    let home = tmp.path().canonicalize().unwrap();
    let config_dir = config_dir(&home);
    std::fs::create_dir_all(&config_dir).unwrap();
    let target = home.join("dotfiles-ma-veille.toml");
    std::fs::write(
        &target,
        "[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = false\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(&target, config_file(&home)).unwrap();

    let mut daemon = start_daemon(&home);
    let watcher_ready = daemon.watch_stderr_for("Watching for config changes");
    watcher_ready
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("daemon never reported its config watcher as ready");

    // What the TUI's `+` modal does: append through the symlink.
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(config_file(&home))
        .unwrap();
    write!(f, "{}", feed_entry(port)).unwrap();
    drop(f);

    fetched
        .recv_timeout(FETCH_TIMEOUT)
        .expect("daemon never fetched a feed added to a symlinked config.toml");
}

/// Regression: on Linux the config has a directory of its own, which nothing creates before
/// the first feed is added. The daemon failed to watch it and gave up, so that feed was
/// never fetched.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn daemon_polls_a_feed_added_when_the_config_directory_did_not_exist() {
    let (port, fetched) = spawn_feed_server();
    let home = Home::new();

    let mut daemon = start_daemon(home.path());
    daemon
        .watch_stderr_for("Watching for config changes")
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("daemon never watched its config");

    std::fs::create_dir_all(config_dir(home.path())).unwrap();
    std::fs::write(config_file(home.path()), feed_entry(port)).unwrap();
    fetched
        .recv_timeout(FETCH_TIMEOUT)
        .expect("daemon never fetched a feed added on a fresh install");
}

/// Saves `text` as many editors do: in a new file, then moved over `path`.
fn save_by_replacing(path: &Path, text: &str) {
    let new = path.with_extension("new");
    std::fs::write(&new, text).unwrap();
    std::fs::rename(&new, path).unwrap();
}

/// Adds a feed to `file` twice, replacing the file each time, and expects each to be fetched.
/// `file` is what the daemon started from `home` reads, directly or through a symlink.
fn assert_every_replacement_is_seen(home: &Path, file: &Path) {
    let mut daemon = start_daemon(home);
    daemon
        .watch_stderr_for("Watching for config changes")
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("daemon never watched its config");

    let mut text = std::fs::read_to_string(file).unwrap();
    for save in ["first", "second"] {
        let (port, fetched) = spawn_feed_server();
        text.push_str(&feed_entry(port));
        save_by_replacing(file, &text);
        fetched
            .recv_timeout(FETCH_TIMEOUT)
            .unwrap_or_else(|_| panic!("the {save} save of the config was not seen"));
    }
}

const NO_FEED: &str = "[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = false\n";

/// Regression: on Linux a watched file is followed, not its name: once an editor had
/// replaced `config.toml`, the daemon watched the deleted one and saw no later change.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn daemon_sees_every_save_that_replaces_the_config() {
    let home = home_with_config(NO_FEED);
    assert_every_replacement_is_seen(home.path(), &config_file(home.path()));
}

/// The same, when the file replaced is the one a symlinked `config.toml` points to.
#[test]
#[cfg(unix)]
fn daemon_sees_every_save_that_replaces_a_symlinked_config() {
    let home = Home::new();
    let dotfiles = home.path().join("dotfiles");
    std::fs::create_dir_all(&dotfiles).unwrap();
    std::fs::create_dir_all(config_dir(home.path())).unwrap();
    let target = dotfiles.join("ma-veille.toml");
    std::fs::write(&target, NO_FEED).unwrap();
    std::os::unix::fs::symlink(&target, config_file(home.path())).unwrap();
    assert_every_replacement_is_seen(home.path(), &target);
}

/// A config that cannot be read, half typed say, must not stop the daemon nor its watch: once
/// repaired, it is reloaded.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn daemon_reloads_a_config_repaired_after_a_mistake() {
    let home = home_with_config(NO_FEED);
    let config = config_file(home.path());
    let mut daemon = start_daemon(home.path());
    let config_log = daemon.watch_stderr_for("[config]");
    config_log
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("daemon never watched its config");

    save_by_replacing(&config, &format!("{NO_FEED}\n[[feeds]]\nname = "));
    config_log
        .recv_timeout(FETCH_TIMEOUT)
        .expect("the daemon's log does not say that the config cannot be read");

    let (port, fetched) = spawn_feed_server();
    save_by_replacing(&config, &format!("{NO_FEED}{}", feed_entry(port)));
    fetched
        .recv_timeout(FETCH_TIMEOUT)
        .expect("the repaired config was not reloaded");
    assert!(daemon.is_running());
}

/// The address of a private feed, never closed: toml's error quotes the line.
const MISTAKE: &str = "[[feeds]]\nname = \"A\"\nurl = \"http://127.0.0.1/rss?token=s3cret\n";

/// Regression: the log quoted the faulty line, the token of a private feed included.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn a_config_mistake_is_logged_without_quoting_the_file() {
    let home = home_with_config(NO_FEED);
    let mut daemon = start_daemon(home.path());
    let log = daemon.watch_stderr_for("");
    wait_for_line(&log, "Watching for config changes");

    save_by_replacing(&config_file(home.path()), MISTAKE);
    wait_for_line(&log, "start ma-veille to see where");
    while let Ok(line) = log.recv_timeout(LIVENESS_WINDOW) {
        assert!(!line.contains("s3cret"), "{line}");
    }
}

/// Waits for a line of the daemon's log that contains `text`. None before it may hold the
/// token of `MISTAKE`.
fn wait_for_line(log: &Receiver<String>, text: &str) {
    loop {
        let line = log
            .recv_timeout(FETCH_TIMEOUT)
            .unwrap_or_else(|_| panic!("not in the daemon's log: {text}"));
        assert!(!line.contains("s3cret"), "{line}");
        if line.contains(text) {
            return;
        }
    }
}

/// Regression: only `--version` was looked at, so `--help` or a typo started the daemon.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn an_unknown_option_is_refused() {
    let home = home_with_config(NO_FEED);
    let mut daemon = start_daemon_with(home.path(), &["--bogus"]);
    daemon
        .watch_stderr_for("--bogus")
        .recv_timeout(LIVENESS_WINDOW)
        .expect("the unknown option is not mentioned");
    assert_eq!(daemon.0.wait().unwrap().code(), Some(2));
}

/// The user has to know which file to repair or to delete.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn a_damaged_database_is_named() {
    let home = home_with_config(NO_FEED);
    let folder = if cfg!(windows) {
        windows_folder("LOCALAPPDATA").join("data")
    } else if cfg!(target_os = "macos") {
        config_dir(home.path())
    } else {
        home.path().join(".local/share/ma-veille")
    };
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("ma-veille.db"), "not a database").unwrap();
    let mut daemon = start_daemon(home.path());
    daemon
        .watch_stderr_for("ma-veille.db")
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("the database is not named");
    assert_eq!(daemon.0.wait().unwrap().code(), Some(1));
}

/// Regression: a mistake in `config.toml` stopped the daemon when it started, while it only
/// logs one made later.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn daemon_started_with_a_config_mistake_waits_for_its_repair() {
    let home = home_with_config("[app]\npoll_interval_secs = \n");
    let mut daemon = start_daemon(home.path());
    daemon
        .watch_stderr_for("start ma-veille to see where")
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("the daemon's log does not say that the config cannot be read");
    std::thread::sleep(LIVENESS_WINDOW);
    assert!(daemon.is_running(), "the daemon stopped");

    let (port, fetched) = spawn_feed_server();
    save_by_replacing(
        &config_file(home.path()),
        &format!("{NO_FEED}{}", feed_entry(port)),
    );
    fetched
        .recv_timeout(FETCH_TIMEOUT)
        .expect("the repaired config was not read");
}

/// Regression: every save of `config.toml` made the daemon fetch every feed again, a change
/// of theme included.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn a_config_change_that_leaves_the_feeds_alone_fetches_nothing() {
    let (port, fetched) = spawn_feed_server();
    let text = format!("{NO_FEED}{}", feed_entry(port));
    let home = home_with_config(&text);
    let mut daemon = start_daemon(home.path());
    daemon
        .watch_stderr_for("Watching for config changes")
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("daemon never watched its config");
    fetched
        .recv_timeout(FETCH_TIMEOUT)
        .expect("daemon never fetched its feed");

    let config = config_file(home.path());
    save_by_replacing(&config, &text.replace("[app]", "[app]\ntheme = \"light\""));
    assert!(
        fetched.recv_timeout(LIVENESS_WINDOW).is_err(),
        "a change of theme made the daemon fetch the feeds again"
    );

    // The watch still works: a change of the feeds is seen.
    let (port, added) = spawn_feed_server();
    save_by_replacing(&config, &format!("{text}{}", feed_entry(port)));
    added
        .recv_timeout(FETCH_TIMEOUT)
        .expect("the feed added next was not fetched");
}

/// Regression: where a symlinked `config.toml` leads was looked up at the start only. Once
/// the file was moved to a dotfiles folder, its later changes were not seen.
#[test]
#[cfg(unix)]
fn daemon_follows_a_config_replaced_by_a_symlink() {
    let home = home_with_config(NO_FEED);
    let config = config_file(home.path());
    let mut daemon = start_daemon(home.path());
    daemon
        .watch_stderr_for("Watching for config changes")
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("daemon never watched its config");

    let dotfiles = home.path().join("dotfiles");
    std::fs::create_dir_all(&dotfiles).unwrap();
    let target = dotfiles.join("ma-veille.toml");
    let (port, fetched) = spawn_feed_server();
    let mut text = format!("{NO_FEED}{}", feed_entry(port));
    std::fs::write(&target, &text).unwrap();
    std::fs::remove_file(&config).unwrap();
    std::os::unix::fs::symlink(&target, &config).unwrap();
    fetched
        .recv_timeout(FETCH_TIMEOUT)
        .expect("the symlink that replaced the config was not seen");

    for save in ["first", "second"] {
        let (port, fetched) = spawn_feed_server();
        text.push_str(&feed_entry(port));
        save_by_replacing(&target, &text);
        fetched
            .recv_timeout(FETCH_TIMEOUT)
            .unwrap_or_else(|_| panic!("the {save} save behind the new symlink was not seen"));
    }
}

/// Regression: the daemon awaited the RSS poller and the brew watcher in a `select!`,
/// so the brew watcher stopping ended `main` and cancelled the RSS poller. The process did
/// not even exit (the config thread kept the runtime alive), so the service manager never
/// restarted it: the daemon stayed up and fetched nothing.
#[test]
#[cfg(unix)]
fn rss_keeps_polling_after_the_brew_watcher_stops() {
    let (port, fetched) = spawn_feed_server();
    let home = home_with_config("[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = true\n");
    // Homebrew never ran here: there is nothing to watch.
    let mut daemon = start_daemon(home.path());
    let brew_stopped = daemon.watch_stderr_for("[brew] Cache directory not found");
    brew_stopped
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("the brew watcher was expected to stop without a cache");
    std::thread::sleep(Duration::from_secs(1));

    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(config_file(home.path()))
        .unwrap();
    write!(f, "{}", feed_entry(port)).unwrap();
    drop(f);

    fetched.recv_timeout(FETCH_TIMEOUT).expect(
        "a feed added after the brew watcher stopped was never fetched: \
         the RSS poller stopped with it",
    );
    assert!(
        daemon.is_running(),
        "the daemon exited although RSS can still run"
    );
}

/// Regression: each file event of a `brew update` was a whole update: the lists compared, the
/// metadata read and the descriptions refreshed, some fifteen times in a row.
#[test]
#[cfg(unix)]
fn one_brew_update_is_handled_once() {
    let home = home_with_config("[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = true\n");
    fake_brew_cache(home.path());
    let list = |kind: &str| brew_api_dir(home.path()).join(format!("{kind}_names.txt"));
    std::fs::write(list("formula"), "git\n").unwrap();
    std::fs::write(list("cask"), "warp\n").unwrap();

    let mut daemon = start_daemon(home.path());
    let brew_log = daemon.watch_stderr_for("[brew]");
    while !brew_log
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("brew watcher never started")
        .contains("Watching")
    {}
    // macOS may still report the files written before the start.
    while brew_log.recv_timeout(Duration::from_secs(2)).is_ok() {}

    // Asleep while the lists are written: on a slow machine, a long pause between two of them
    // would make two updates, rightly.
    let signal = |name: &str| {
        let pid = daemon.0.id().to_string();
        let sent = Command::new("kill").args([name, &pid]).status().unwrap();
        assert!(sent.success());
    };
    signal("-STOP");
    let mut formulae = "git\n".to_string();
    for name in ["mise", "ripgrep", "uv"] {
        formulae.push_str(&format!("{name}\n"));
        std::fs::write(list("formula"), &formulae).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::write(list("cask"), "warp\nzed\n").unwrap();
    signal("-CONT");

    let mut logged = Vec::new();
    while let Ok(line) = brew_log.recv_timeout(Duration::from_secs(3)) {
        logged.push(line);
    }
    // The cache holds no metadata, which each update says once.
    let (updates, others): (Vec<_>, Vec<_>) = logged
        .iter()
        .partition(|line| line.contains("No package metadata"));
    assert_eq!(updates.len(), 1, "{logged:?}");
    assert_eq!(others, ["[brew] Update: 3 new formulae, 1 new casks"]);

    // An update that brings nothing new is logged too.
    std::fs::write(list("cask"), "warp\n").unwrap();
    let mut nothing_new = String::new();
    while !nothing_new.contains("Update:") {
        nothing_new = brew_log
            .recv_timeout(STARTUP_TIMEOUT)
            .expect("an update without a new package was not logged");
    }
    assert_eq!(nothing_new, "[brew] Update: 0 new formulae, 0 new casks");
}

/// Regression: the watcher stopped at once when a list was missing at its start and, on Linux,
/// followed the list Homebrew moves away at each update, not the new one.
#[test]
#[cfg(unix)]
fn a_list_that_homebrew_replaces_is_still_followed() {
    let home = home_with_config("[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = true\n");
    let api = brew_api_dir(home.path());
    std::fs::create_dir_all(&api).unwrap();
    std::fs::write(api.join("cask_names.txt"), "warp\n").unwrap();

    let mut daemon = start_daemon(home.path());
    let log = daemon.watch_stderr_for("[brew]");
    let wait_for = |expected: &str| {
        while !log
            .recv_timeout(STARTUP_TIMEOUT)
            .unwrap_or_else(|_| panic!("never logged: {expected}"))
            .contains(expected)
        {}
    };
    wait_for("Watching");
    let list = api.join("formula_names.txt");
    std::fs::write(&list, "git\n").unwrap();
    wait_for("Recorded 1 formula names");
    for names in ["git\nuv\n", "git\nmise\nuv\n"] {
        std::fs::rename(&list, api.join("formula_names.before.txt")).unwrap();
        std::fs::write(&list, names).unwrap();
        wait_for("Update: 1 new formulae");
        // What the rename itself wakes up, once the new list is there.
        while log.recv_timeout(Duration::from_secs(1)).is_ok() {}
    }
}

// Regression: a cache moved with `HOMEBREW_CACHE` was looked for in its usual place.
#[test]
#[cfg(unix)]
fn the_cache_is_followed_where_homebrew_cache_says() {
    let home = home_with_config("[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = true\n");
    let moved = home.path().join("elsewhere");
    std::fs::create_dir_all(moved.join("api")).unwrap();
    let mut daemon = start(daemon_command(home.path()).env("HOMEBREW_CACHE", &moved));
    let first_line = daemon
        .watch_stderr_for("[brew] ")
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("nothing said about Homebrew");
    assert!(
        !first_line.contains("not found"),
        "looked elsewhere: {first_line}"
    );
}

/// Regression: `poll_interval_secs = 0` was taken as is, and `sleep(0)` returns at
/// once: the daemon fetched every feed in a tight loop, hammering the servers.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn a_zero_poll_interval_does_not_fetch_in_a_loop() {
    let (port, fetched) = spawn_feed_server();
    let home = home_with_config(&format!(
        "[app]\npoll_interval_secs = 0\n\n[brew]\nenabled = false\n{}",
        feed_entry(port)
    ));
    let mut daemon = start_daemon(home.path());
    let _stderr = daemon.watch_stderr_for("never printed");
    fetched.recv_timeout(STARTUP_TIMEOUT).expect("first fetch");
    std::thread::sleep(Duration::from_secs(3));
    let more = fetched.try_iter().count();
    assert!(
        more == 0,
        "{more} more fetches within 3 s of the first one: the zero interval was not raised"
    );
}

/// Regression: a feed answering with an HTTP error was parsed anyway, and the log said
/// only `Fetch error: <parse error>`, naming neither the feed nor the status. The
/// User-Agent also stayed `ma-veille/0.1` whatever the version.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn a_feed_error_names_the_feed_and_the_status() {
    let (port, requests) = spawn_server("404 Not Found", "<html>gone</html>");
    let home = home_with_config(&format!(
        "[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = false\n{}",
        feed_entry(port)
    ));
    let mut daemon = start_daemon(home.path());
    let logged = daemon.watch_stderr_for("Fetch error for \"Test\": HTTP status client error (404");
    let request = requests
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("feed requested");
    let ua = format!("ma-veille/{}", env!("CARGO_PKG_VERSION"));
    assert!(
        request
            .to_lowercase()
            .contains(&format!("user-agent: {ua}")),
        "User-Agent is not {ua}: {request}"
    );
    logged
        .recv_timeout(Duration::from_secs(10))
        .expect("no log line names the feed and its 404 status");
}

/// Regression: a feed whose server cannot be reached was logged without the reason.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn an_unreachable_feed_is_logged_with_the_reason() {
    // Nothing listens on port 1, and the system never hands it out: a port freed for this
    // test went to the feed server of another one.
    let home = home_with_config(&format!("{NO_FEED}{}", feed_entry(1)));
    let mut daemon = start_daemon(home.path());
    // "Connection refused", or on Windows "the target machine actively refused it".
    let refused = daemon.watch_stderr_for("refused");
    refused
        .recv_timeout(STARTUP_TIMEOUT)
        .expect("the log does not say why the feed could not be fetched");
}

/// Regression: what was fetched while an editor saved config.toml was dropped, as the file is
/// empty for a moment.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn a_feed_fetched_while_the_config_is_being_saved_is_stored() {
    let (port, asked, answer) = spawn_slow_feed_server();
    let config = format!("{NO_FEED}{}", feed_entry(port));
    let home = home_with_config(&config);
    let mut daemon = start_daemon(home.path());
    let stored_one = daemon.watch_stderr_for("[rss] 1 new item(s)");

    asked.recv_timeout(STARTUP_TIMEOUT).unwrap();
    std::fs::write(config_file(home.path()), "").unwrap();
    answer.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(config_file(home.path()), config).unwrap();
    stored_one
        .recv_timeout(Duration::from_secs(10))
        .expect("the item fetched during the save was dropped");
}

/// Serves one feed, once: says when it is asked for, and answers when told.
fn spawn_slow_feed_server() -> (u16, Receiver<()>, mpsc::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (asked, was_asked) = mpsc::channel();
    let (answer, answers) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0u8; 2048]);
        asked.send(()).unwrap();
        answers.recv().unwrap();
        let length = FEED_BODY.len();
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{FEED_BODY}"
        );
    });
    (port, was_asked, answer)
}

/// A feed removed while it is being fetched must stay without its items: the TUI may have
/// just deleted them, as the user asked.
#[test]
#[cfg_attr(windows, ignore = "uses the real folders: CI only")]
fn a_feed_removed_while_it_is_fetched_stores_nothing() {
    const OTHER_FEED: &str = r#"<rss version="2.0"><channel><title>Kept</title>
        <item><title>Kept</title><guid>kept-1</guid></item></channel></rss>"#;
    let (slow_port, slow_feed_asked, answer) = spawn_slow_feed_server();
    let (port, _requests) = spawn_server("200 OK", OTHER_FEED);
    let settings = "[app]\npoll_interval_secs = 3600\n\n[brew]\nenabled = false\n";
    let kept = format!("{settings}{}", feed_entry(port).replace("Test", "Kept"));
    let home = home_with_config(&format!("{kept}{}", feed_entry(slow_port)));
    let mut daemon = start_daemon(home.path());
    let stored_one = daemon.watch_stderr_for("[rss] 1 new item(s)");

    slow_feed_asked.recv_timeout(STARTUP_TIMEOUT).unwrap();
    save_by_replacing(&config_file(home.path()), &kept);
    answer.send(()).unwrap();
    stored_one
        .recv_timeout(Duration::from_secs(10))
        .expect("the items of the removed feed were stored with those of the other");
}
