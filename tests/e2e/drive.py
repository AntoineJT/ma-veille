"""Drive ma-veille end to end — the real daemon and the real TUI — in an isolated HOME.

Usage: drive.py <bin_dir> <home> <scenario> <feed_base_url>
  scenario: upgrade — HOME holds a copy of an existing DB and a config with feed "Feed A"
            fresh   — HOME has no config.toml and no DB, as right after `brew install`

Prints one `OK`/`KO` line per check and a `SUMMARY` line, saves the screen after each
step under <home>/screens/, and exits non-zero when a check fails. A TUI that exits
before the end is a KO, never a traceback; the daemon is stopped in every case.
Needs `pyte` (a terminal emulator) importable: run.sh provides it.
"""

import fcntl
import os
import pty
import select
import signal
import sqlite3
import struct
import subprocess
import sys
import termios
import time

import pyte

BIN, HOME, SCENARIO, BASE = sys.argv[1:5]
# Only HOME decides where the app's files go: no override may point at the user's own.
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("XDG_", "MA_VEILLE_"))}
ENV.update(HOME=HOME, TERM="xterm-256color")
if sys.platform == "darwin":
    CONFIG_DIR = DATA_DIR = "Library/Application Support/ma-veille"
    CACHE_DIR = "Library/Caches"
else:
    CONFIG_DIR, DATA_DIR, CACHE_DIR = ".config/ma-veille", ".local/share/ma-veille", ".cache"
API = os.path.join(HOME, CACHE_DIR, "Homebrew/api")
CFG = os.path.join(HOME, CONFIG_DIR, "config.toml")
DB = os.path.join(HOME, DATA_DIR, "ma-veille.db")
SCREENS = os.path.join(HOME, "screens")
DAEMON_LOG = os.path.join(HOME, "daemon.err")
COLS, ROWS = 120, 40
os.makedirs(SCREENS, exist_ok=True)
VERSION = subprocess.run(
    [os.path.join(BIN, "ma-veille"), "--version"], capture_output=True, text=True, env=ENV
).stdout.strip()
results = []


def check(name, ok, detail=""):
    results.append(ok)
    print(f"{'OK' if ok else 'KO'}  {name}{(' — ' + detail) if detail else ''}", flush=True)


def row(query):
    if not os.path.exists(DB):
        return None
    con = sqlite3.connect(f"file:{DB}?mode=ro", uri=True, timeout=10)
    try:
        return con.execute(query).fetchone()
    finally:
        con.close()


def scalar(query):
    found = row(query)
    return found and found[0]


def daemon_log_text():
    with open(DAEMON_LOG) as f:
        return f.read()


class TuiExited(Exception):
    """The TUI process ended while a step still needed it."""


class Tui:
    """The TUI in a pseudo-terminal, read through pyte. Records every screen state seen,
    to catch messages shown only briefly."""

    def __init__(self):
        self.screen = pyte.Screen(COLS, ROWS)
        self.stream = pyte.ByteStream(self.screen)
        self.frames = []
        self.asked = 0  # times the terminal was asked for its background
        self.status = None  # wait status, once reaped
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))
            os.execve(os.path.join(BIN, "ma-veille"), ["ma-veille"], ENV)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))

    def text(self):
        return "\n".join(self.screen.display)

    def alive(self):
        if self.status is None:
            done, st = os.waitpid(self.pid, os.WNOHANG)
            if done:
                self.status = st
        return self.status is None

    def pump(self, seconds=0.2):
        end = time.time() + seconds
        while time.time() < end:
            ready, _, _ = select.select([self.fd], [], [], 0.05)
            if ready:
                try:
                    data = os.read(self.fd, 65536)
                except OSError:  # the TUI closed the terminal: it exited
                    return
                self.stream.feed(data)
                if b"\x1b]11;?" in data:  # then for its attributes: a black terminal
                    self.asked += 1
                    os.write(self.fd, b"\x1b]11;rgb:0000/0000/0000\x1b\\\x1b[?65;1c")
                self.frames.append(self.text())

    def wait_for(self, needle, timeout=15):
        end = time.time() + timeout
        while time.time() < end:
            self.pump(0.3)
            if needle in self.text():
                return True
            if not self.alive():
                return False
        return False

    def send(self, data, settle=0.4):
        if not self.alive():  # on Linux, writing to its terminal still works
            raise TuiExited
        try:
            os.write(self.fd, data)
        except OSError:
            raise TuiExited from None
        self.pump(settle)

    def shot(self, name):
        with open(os.path.join(SCREENS, name + ".txt"), "w") as f:
            f.write(self.text())

    def stop(self):
        if self.alive():
            os.kill(self.pid, signal.SIGKILL)
            os.waitpid(self.pid, 0)


def scenario(tui):
    ok = tui.wait_for("Sources", 10)
    tui.shot("01-start")
    check("TUI starts", ok)
    if SCENARIO == "upgrade":
        ok = tui.wait_for("Feed A", 15)
        has_brew = (scalar("select count(*) from items where kind = 'brew'") or 0) > 0
        check("sources are listed (Feed A, and Homebrew when the copied DB has brew items)",
              ok and (not has_brew or "Homebrew" in tui.text()))

    tui.send(b"?")
    ok = tui.wait_for(VERSION, 5)
    tui.shot("02-help")
    check(f"help overlay shows the version ({VERSION})", ok)
    tui.send(b"\x1b", 0.5)
    check("Esc closes the help overlay", VERSION not in tui.text())

    tui.send(b"+")
    ok = tui.wait_for("URL", 5)
    tui.shot("03-add-modal")
    check("+ opens the Add Feed modal", ok)
    tui.send(f"{BASE}/feedB.xml".encode(), 0.5)
    tui.send(b"\t", 0.5)  # to the Name field, prefilled with a suggestion
    tui.send(b"\r", 1.0)
    tui.shot("04-added")
    check("the modal closes and the status bar confirms the feed was added",
          "Add Feed" not in tui.text() and " added" in tui.screen.display[-1],
          tui.screen.display[-1].strip()[:60])
    config = open(CFG).read() if os.path.exists(CFG) else ""
    check("the feed is written to config.toml", f"{BASE}/feedB.xml" in config)

    ok = tui.wait_for("Hello B", 30)
    tui.shot("05-feed-b")
    check("the daemon fetches the new feed and the TUI shows its item", ok)

    # On the new feed, last by name in both scenarios or not: found by its selected row.
    tui.send(b"f")
    for _ in range(50):
        if any("▶" in row and "feedB.xml" in row for row in tui.screen.display):
            break
        tui.send(b"j", 0.2)
    tui.shot("06-feeds")
    tui.send(b"p", 0.6)
    check("the Feeds window pauses a feed",
          any("paused" in row and "feedB.xml" in row for row in tui.screen.display)
          and "enabled = false" in open(CFG).read(), tui.screen.display[-1].strip()[:60])
    tui.send(b"x", 0.6)
    tui.shot("07-remove-feed")
    asked = "Also delete its item" in tui.text()
    tui.send(b" ")
    tui.send(b"\r", 1.0)
    left = scalar("select count(*) from items where title = 'Hello B'")
    check("the Feeds window removes a feed, and its items when asked",
          asked and "feedB.xml" not in open(CFG).read() and left == 0, f"{left} item(s) left")
    tui.send(b"\x1b")

    with open(os.path.join(API, "formula_names.txt"), "a") as f:
        f.write("\nzz-app-check\n")
    end = time.time() + 20
    found = False
    while time.time() < end and not found:
        tui.pump(0.5)
        found = scalar("select count(*) from items where guid = 'brew:formula:zz-app-check'") == 1
    tui.shot("08-brew")
    check("a formula added to Homebrew's list is reported", found)
    tui.wait_for("zz-app-check", 10)  # Homebrew may be the only source left to filter on

    # Adding a feed left the focus on Sources: one Tab reaches Items, two more come back to
    # Sources, where j then Enter filters on the first source (marked ►). Never Enter or `o`
    # on Items: that opens the real browser.
    for key in [b"\t", b"j", b"j", b"k", b"\t", b"\t", b"j", b"\r"]:
        tui.send(key, 0.3)
    tui.shot("09-source-filter")
    check("Enter on a source in the Sources panel filters on it", "► " in tui.text())
    for key in [b"u", b"u", b"T", b"T", b"T", b"T", b"/", b"x", b"\x1b"]:
        tui.send(key, 0.3)
    tui.pump(1)
    tui.shot("10-keys")
    check("navigation, unread toggle, themes and text filter keep the TUI alive", tui.alive())

    # In dark, the first theme again after four T.
    corners = []
    for key in [b"\x1b", b"b", b"b"]:
        tui.send(key, 0.4)
        corners.append(tui.screen.buffer[0][0].bg)
    # Detected by default, so dark starts on it; upgrade's config says "off".
    auto = SCENARIO == "fresh"
    check("the terminal's background is detected unless turned off, and b switches it",
          tui.asked == auto and [c == "default" for c in corners] == [auto, not auto, auto],
          f"{corners}, asked {tui.asked} time(s)")
    confirmed = "background" in tui.screen.display[-1]
    tui.pump(2.5)
    check("the confirmation of b leaves the status bar on its own",
          confirmed and "[q] Quit" in tui.screen.display[-1], tui.screen.display[-1].strip()[:60])

    # Nothing on the screen is about to change any more: only the look for news, every
    # 5 s, may draw it again. The margin is for a drawing read in two parts.
    drawn = len(tui.frames)
    tui.pump(4)
    drawn = len(tui.frames) - drawn
    check("the TUI rests while nothing changes", tui.alive() and drawn <= 2,
          f"drew {drawn} time(s) in 4 s")

    # Light, on the terminal's background: neither is what a first start shows.
    for key in [b"\x1b", b"T", b"b"]:
        tui.send(key, 0.3)
    tui.send(b"q", 1.0)
    end = time.time() + 5
    while time.time() < end and tui.alive():
        tui.pump(0.2)
    check("q quits with status 0", tui.status is not None and os.WEXITSTATUS(tui.status) == 0,
          f"wait status {tui.status}")


def second_start(tui):
    ok = tui.wait_for("Sources", 10)
    corner = tui.screen.buffer[0][0].bg
    tui.send(b"b", 0.4)
    tui.shot("09-second-start")
    check("the last theme and its background are back at the next start",
          ok and corner == "default" and "light: on its own" in tui.screen.display[-1],
          f"{corner}, {tui.screen.display[-1].strip()[:60]}")


# What an upgrade must keep, as it was before the new version opened the database.
OLD_ITEMS = "select count(*), sum(read), max(id) from items"
old_items = row(OLD_ITEMS) if SCENARIO == "upgrade" else None

# Its own session and no stdout: the daemon never holds the caller's pipe, so even a
# daemon left behind could not hang `run.sh | tail`. It is stopped in every case.
with open(DAEMON_LOG, "w") as log:
    daemon = subprocess.Popen([os.path.join(BIN, "ma-veille-daemon")], env=ENV, stderr=log,
                              stdout=subprocess.DEVNULL, start_new_session=True)
tui = None
# The daemon is out of our process group: a SIGTERM to the group (a stopped job) would
# kill only us and orphan it. Turn the signals into an exit, so `finally` runs.
for sig in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT):
    signal.signal(sig, lambda signum, _frame: sys.exit(128 + signum))
try:
    time.sleep(3)
    if SCENARIO == "fresh":
        before = daemon_log_text().count("Config changed")
        time.sleep(8)
        reloads = daemon_log_text().count("Config changed") - before
        check("no config reload loop while config.toml is absent", reloads <= 1,
              f"{reloads} reload(s) in 8 s with nothing changing")
    tui = Tui()
    try:
        scenario(tui)
        tui.stop()
        tui = Tui()
        second_start(tui)
    except TuiExited:
        tui.alive()
        tui.shot("99-exited")
        check("the TUI runs every step", False, f"TUI exited early, wait status {tui.status}")
    check("the daemon is still running", daemon.poll() is None)
finally:
    if tui is not None:
        tui.stop()
    if daemon.poll() is None:
        daemon.terminate()
        try:
            daemon.wait(5)
        except subprocess.TimeoutExpired:
            daemon.kill()
            daemon.wait()

if old_items:
    kept = row(f"{OLD_ITEMS} where id <= {old_items[2] or 0}")
    check("the items of the older database are kept, and those read stay read",
          kept == old_items, f"{old_items} before, {kept} after")

fatal = [l for l in daemon_log_text().splitlines() if "Fatal" in l or "panicked" in l]
check("no Fatal or panic in the daemon log", not fatal, "; ".join(fatal[:3]))

print(f"SUMMARY {SCENARIO}: {sum(results)}/{len(results)} checks passed — screens in {SCREENS}")
sys.exit(0 if all(results) else 1)
