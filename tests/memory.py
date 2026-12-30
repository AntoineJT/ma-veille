# SPDX-License-Identifier: GPL-3.0-or-later
"""Measure the memory the real daemon and the real TUI take, in an isolated HOME.

Usage: memory.py <bin_dir>

Both have what a regular user has: ten feeds of 1,000 items, and for the daemon the
catalogue of Homebrew. Prints `<program> <rest|peak> <bytes>` for each: `rest` once it has
nothing left to do, `peak` the most it took until then. Each is the median of several runs.
Needs nothing but Python. On Windows the folders of the app cannot be moved: it runs in the
CI only, as it would write over the config and the database of its user.
"""

import contextlib
import ctypes
import functools
import http.server
import json
import os
import shutil
import sqlite3
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor

WINDOWS = sys.platform == "win32"
if not WINDOWS:
    import fcntl
    import termios

EXE = ".exe" if WINDOWS else ""
FEEDS, ITEMS = 10, 1_000
RUNS = 3 if WINDOWS else 5  # one after the other there: they share their folders
CALM = 2  # seconds, with less than 20 ms of work
REST = 12  # seconds: macOS takes back the memory a program no longer uses after about ten
POLL = 5  # seconds between two looks of the TUI at the database
TIMEOUT = 60


@functools.cache
def feed(number):
    text = "&lt;p&gt;What it is about, in a &lt;em&gt;few&lt;/em&gt; words.&lt;/p&gt;" * 5
    items = "".join(
        f"<item><title>Some news worth reading, number {n}</title><guid>{number}-{n}</guid>"
        f"<link>https://example.com/{number}/{n}</link>"
        f"<pubDate>Mon, 21 Dec 2026 {n // 60:02}:{n % 60:02}:00 +0000</pubDate>"
        f"<description>{text}</description></item>"
        for n in range(ITEMS)
    )
    return f'<rss version="2.0"><channel><title>Feed</title>{items}</channel></rss>'.encode()


class Feeds(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = feed(int(self.path.strip("/")))
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    request_queue_size = 2 * RUNS * FEEDS  # each daemon asks for them all at once


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as file:
        file.write(text)


def folders(home):
    """Those of config.toml, then of the database."""
    if WINDOWS:
        return [os.path.join(os.environ[name], "ma-veille") for name in ("APPDATA", "LOCALAPPDATA")]
    if sys.platform == "darwin":
        return (f"{home}/Library/Application Support/ma-veille",) * 2
    return f"{home}/.config/ma-veille", f"{home}/.local/share/ma-veille"


def config_path(home):
    return f"{folders(home)[0]}{'/config' if WINDOWS else ''}/config.toml"


def database(home):
    return f"{folders(home)[1]}{'/data' if WINDOWS else ''}/ma-veille.db"


def fill(home, port):
    """The files of a user: config.toml, and the cache of Homebrew."""
    for folder in folders(home):
        shutil.rmtree(folder, ignore_errors=True)  # of the last run, on Windows
    feeds = "".join(
        f'[[feeds]]\nname = "Feed {n}"\nurl = "http://127.0.0.1:{port}/{n}"\n' for n in range(FEEDS)
    )
    write(config_path(home), feeds)
    about = {"desc": "Tool that does one thing", "homepage": "https://example.com"}
    formula = {**about, "stable_version": "1.2.3", "license": "MIT", "stable_dependencies": ["zlib"]}
    formulae = {f"formula-{n}": formula for n in range(8_000)}
    casks = {f"cask-{n}": {**about, "version": "1.2.3"} for n in range(7_000)}
    api = f"{home}/Homebrew/api"
    write(f"{api}/formula_names.txt", "\n".join(formulae))
    write(f"{api}/cask_names.txt", "\n".join(casks))
    payload = json.dumps({"formulae": formulae, "casks": casks})
    write(f"{api}/internal/packages.bench.jws.json", json.dumps({"payload": payload}))


def ask(home, query):
    """Closed at once: Windows does not delete a file in use."""
    with contextlib.closing(sqlite3.connect(database(home), timeout=10)) as db, db:
        return db.execute(query).fetchone()


def stored(home):
    if not os.path.exists(database(home)):
        return 0
    try:
        return ask(home, "SELECT count(*) FROM items")[0]
    except sqlite3.OperationalError:  # being created
        return 0


def usage(process):
    """The seconds of processor the program has used, the memory it takes and the most it took:
    what the task manager of each system shows."""
    if WINDOWS:
        handle = ctypes.c_void_p(int(process._handle))
        times = (ctypes.c_uint64 * 4)()  # creation, exit, kernel, user
        at = [ctypes.byref(times, 8 * n) for n in range(4)]
        # PROCESS_MEMORY_COUNTERS: two 32-bit numbers, then the peak, the current size…
        memory = (ctypes.c_size_t * 9)()
        size = ctypes.sizeof(memory)
        if not (
            ctypes.windll.kernel32.GetProcessTimes(handle, *at)
            and ctypes.windll.kernel32.K32GetProcessMemoryInfo(handle, memory, size)
        ):
            sys.exit("Windows does not say what the program uses")
        return (times[2] + times[3]) / 1e7, memory[2], memory[1]
    if sys.platform == "darwin":
        # rusage_info_v4: an identifier of 16 bytes, then 64-bit numbers.
        info = (ctypes.c_uint64 * 64)()
        if ctypes.CDLL(None).proc_pid_rusage(process.pid, 4, info):
            sys.exit("macOS does not say what the program uses")
        numbers = info[2:]
        return (numbers[0] + numbers[1]) / 1e9, numbers[7], numbers[28]
    with open(f"/proc/{process.pid}/stat") as file:
        ticks = file.read().rsplit(")", 1)[1].split()[11:13]
    with open(f"/proc/{process.pid}/status") as file:
        fields = dict(line.split(":", 1) for line in file)
    rest, peak = (int(fields[name].split()[0]) * 1024 for name in ("VmRSS", "VmHWM"))
    return sum(map(int, ticks)) / os.sysconf("SC_CLK_TCK"), rest, peak


def wait_until_calm(process):
    for _ in range(TIMEOUT // CALM):
        before = usage(process)[0]
        time.sleep(CALM)
        if process.poll() is not None:
            sys.exit("the program has stopped")
        if usage(process)[0] - before < 0.02:
            return
    sys.exit("the program never stops working")


def once_at_rest(process):
    wait_until_calm(process)
    time.sleep(REST)
    return usage(process)[1:]


def daemon(program, env):
    process = subprocess.Popen([program], env=env, stderr=subprocess.DEVNULL)
    try:
        end = time.monotonic() + TIMEOUT
        while stored(env["HOME"]) < FEEDS * ITEMS:
            if time.monotonic() > end or process.poll() is not None:
                sys.exit("the daemon did not store the items")
            time.sleep(0.2)
        return once_at_rest(process)
    finally:
        process.kill()
        process.wait()


def in_a_terminal(program, env):
    """Starts the TUI, which needs a terminal. Also gives what it draws, except on Windows."""
    if WINDOWS:
        console = subprocess.CREATE_NEW_CONSOLE
        return subprocess.Popen([program], env=env, creationflags=console), None
    ours, its = os.openpty()
    fcntl.ioctl(its, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 140, 0, 0))
    process = subprocess.Popen([program], env=env, stdin=its, stdout=its, stderr=its)
    os.close(its)
    screen = bytearray()

    def read():
        with contextlib.suppress(OSError):  # the TUI has exited
            while data := os.read(ours, 65536):
                screen.extend(data)
        os.close(ours)

    threading.Thread(target=read, daemon=True).start()
    return process, screen


def tui(program, env):
    process, screen = in_a_terminal(program, env)
    try:
        wait_until_calm(process)
        if screen is not None and b"Feed 0" not in screen:
            sys.exit("the TUI does not show the feeds")
        # What the daemon does all day: the TUI then reads the items again.
        ask(env["HOME"], "UPDATE items SET read = 1 WHERE id = 1")
        time.sleep(POLL)
        return once_at_rest(process)
    finally:
        process.kill()
        process.wait()


def run(programs, port):
    with tempfile.TemporaryDirectory() as home:
        fill(home, port)
        # Elsewhere HOME decides where the files go: nothing may point at the user's own.
        env = {k: v for k, v in os.environ.items() if not k.startswith("XDG_")}
        env.update(HOME=home, HOMEBREW_CACHE=f"{home}/Homebrew", TERM="xterm-256color")
        return {  # in this order: the daemon stores what the TUI shows
            "ma-veille-daemon": daemon(f"{programs}/ma-veille-daemon{EXE}", env),
            "ma-veille": tui(f"{programs}/ma-veille{EXE}", env),
        }


def main():
    if WINDOWS and not os.environ.get("CI"):
        sys.exit("It would write over your config and your database: let the CI do it")
    programs = os.path.abspath(sys.argv[1])
    server = Server(("127.0.0.1", 0), Feeds)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    # Together where they can be, as they mostly wait.
    with ThreadPoolExecutor(1 if WINDOWS else RUNS) as pool:
        runs = list(pool.map(lambda _: run(programs, server.server_port), range(RUNS)))
    for program in ("ma-veille", "ma-veille-daemon"):
        measures = [measured[program] for measured in runs]
        print(f"{program}: {measures}", file=sys.stderr)
        for name, values in zip(("rest", "peak"), zip(*measures)):
            print(program, name, statistics.median(values))


main()
