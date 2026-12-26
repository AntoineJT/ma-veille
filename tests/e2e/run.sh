#!/usr/bin/env bash
# End-to-end test of ma-veille: builds the release binaries, then runs the real daemon
# and the real TUI in isolated HOMEs, against feeds served locally, and checks what
# a user would see. Never touches the user's own config, database or Homebrew.
#
# Usage: run.sh [--bin DIR] [--db PATH] [--work DIR] [scenario...]
#   scenario  upgrade (default with fresh): a copy of an existing database
#             fresh: no config, no database, as right after `brew install`; also checks
#             the daemon does not reload its config in a loop while config.toml is absent
#   --bin     use these binaries instead of building `cargo build --release`
#   --db      database to copy for `upgrade` (default: the user's own, read-only copy;
#             that of ma-veille 0.5.0, ma-veille-0.5.0.sql, when there is none; a given
#             path must exist). The copy is deleted once the scenario has passed
#   --work    working directory (default: a new temporary one, kept for inspection);
#             must be empty or one this script made before, as its scenario folders
#             are deleted and recreated
# Env: APP_TEST_VENV — a venv that has pyte; otherwise one is created in the work
#      directory and requirements.txt installed in it (needs the network).
# Exit status: 0 when every check of every scenario passed, 1 when a check failed,
# 2 when the test could not run (usage, binaries, pyte, feed server).
set -euo pipefail
# Where each system keeps the app's files and Homebrew's cache, under HOME (as in drive.py).
case "$(uname)" in
    Darwin) config_dir="Library/Application Support/ma-veille" data_dir=$config_dir cache_dir="Library/Caches" ;;
    Linux) config_dir=".config/ma-veille" data_dir=".local/share/ma-veille" cache_dir=".cache" ;;
    *) echo "run.sh runs on macOS and Linux only" >&2; exit 2 ;;
esac
need() { [[ $# -ge 2 ]] || { echo "$1 needs a value" >&2; exit 2; }; }

here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
bin="" db="" work=""
scenarios=()
while [[ $# -gt 0 ]]; do
    case "$1" in
        --bin) need "$@"; bin=$2; shift 2 ;;
        --db) need "$@"; db=$2; shift 2 ;;
        --work) need "$@"; work=$2; shift 2 ;;
        upgrade|fresh) scenarios+=("$1"); shift ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
[[ ${#scenarios[@]} -eq 0 ]] && scenarios=(upgrade fresh)
if [[ -n "$db" ]] && [[ ! -f "$db" ]]; then echo "no database at --db $db" >&2; exit 2; fi
db=${db:-"$HOME/$data_dir/ma-veille.db"}
work=${work:-$(mktemp -d "${TMPDIR:-/tmp}/ma-veille-app-test.XXXXXX")}
mkdir -p "$work"
if [[ -n "$(ls -A "$work")" ]] && [[ ! -f "$work/.ma-veille-app-test" ]]; then
    echo "--work $work is not empty and was not made by run.sh: give an empty directory" >&2
    exit 2
fi
touch "$work/.ma-veille-app-test"

if [[ -z "$bin" ]]; then
    (cd "$repo" && cargo build --release --quiet) || exit 2
    # Where cargo put them: CARGO_TARGET_DIR, or build.target-dir, or target/.
    bin="$(cd "$repo" && cargo metadata --no-deps --format-version 1 \
        | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release"
fi
for b in ma-veille ma-veille-daemon; do
    if [[ ! -x "$bin/$b" ]]; then echo "no executable $bin/$b: build it or fix --bin" >&2; exit 2; fi
done

# pyte, a terminal emulator, reads the TUI's screen. Kept in a venv under $work.
venv="${APP_TEST_VENV:-$work/venv}"
if ! "$venv/bin/python" -I -c "import pyte" 2>/dev/null; then
    python3 -m venv "$venv"
    "$venv/bin/pip" install --quiet --require-hashes --requirement "$here/requirements.txt" \
        || { echo "cannot install pyte (offline?): set APP_TEST_VENV to a venv that has it" >&2; exit 2; }
fi

# Two RSS feeds served on a free local port.
www="$work/www"; mkdir -p "$www"
now=$(LC_ALL=C date -u "+%a, %d %b %Y %H:%M:%S +0000")
for x in A B; do
    cat > "$www/feed$x.xml" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>Feed $x</title><link>https://example.com/$x</link><description>test</description>
<item><title>Hello $x</title><link>https://example.com/$x/1</link><guid>app-test-$x-1</guid><pubDate>$now</pubDate></item>
</channel></rss>
EOF
done
port=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
python3 -I -m http.server "$port" --bind 127.0.0.1 --directory "$www" >/dev/null 2>&1 &
server=$!
drive=""
# drive.py turns SIGTERM into a clean exit that stops the TUI and the daemon. Every
# command is guarded: under set -e, one failing would end the trap before the server.
cleanup() {
    if [[ -n "$drive" ]]; then kill -TERM "$drive" 2>/dev/null || true; wait "$drive" 2>/dev/null || true; fi
    kill "$server" 2>/dev/null || true
}
trap cleanup EXIT
trap 'exit 143' TERM HUP INT
for _ in $(seq 50); do curl -sf "http://127.0.0.1:$port/feedA.xml" >/dev/null && break; sleep 0.1; done
curl -sf "http://127.0.0.1:$port/feedA.xml" >/dev/null \
    || { echo "the local feed server did not start on port $port" >&2; exit 2; }

# Homebrew's name lists: the real ones when this machine has them, else a synthetic catalogue.
real_api="$HOME/$cache_dir/Homebrew/api"
seed_brew() { # $1: HOME
    local api="$1/$cache_dir/Homebrew/api" kind
    mkdir -p "$api"
    for kind in formula cask; do
        if [[ -s "$real_api/${kind}_names.txt" ]]; then
            cp "$real_api/${kind}_names.txt" "$api/"
        else
            seq -f "$kind-%g" 3000 > "$api/${kind}_names.txt"
        fi
        cp "$api/${kind}_names.txt" "$api/${kind}_names.before.txt"
    done
}

failed=0
for scenario in "${scenarios[@]}"; do
    scenario_dir="$work/$scenario"
    rm -rf "$scenario_dir"
    seed_brew "$scenario_dir"
    if [[ "$scenario" = upgrade ]]; then
        mkdir -p "$scenario_dir/$config_dir" "$scenario_dir/$data_dir"
        if [[ -f "$db" ]]; then
            # .backup takes a quoted path: back up to a name with no quote, then move it.
            snap=$(mktemp "${TMPDIR:-/tmp}/ma-veille-db.XXXXXX")
            sqlite3 -readonly "$db" ".backup '$snap'" \
                || { rm -f "$snap"; echo "cannot copy $db (locked or corrupt?)" >&2; exit 2; }
            mv "$snap" "$scenario_dir/$data_dir/ma-veille.db"
        else
            echo "no database at $db: upgrade starts from that of ma-veille 0.5.0"
            python3 -I -c 'import sqlite3, sys
con = sqlite3.connect(sys.argv[2])
con.executescript(open(sys.argv[1]).read())' "$here/ma-veille-0.5.0.sql" "$scenario_dir/$data_dir/ma-veille.db"
        fi
        printf '[app]\nterminal_background = "off"\n\n[[feeds]]\nname = "Feed A"\nurl = "http://127.0.0.1:%s/feedA.xml"\n' "$port" > "$scenario_dir/$config_dir/config.toml"
    fi
    echo "=== $scenario"
    # In the background, so a signal to this script reaches it through the trap.
    "$venv/bin/python" -I "$here/drive.py" "$bin" "$scenario_dir" "$scenario" "http://127.0.0.1:$port" &
    drive=$!
    if wait $drive; then
        # It may be a copy of the user's own, which nobody needs any more.
        rm -f "$scenario_dir/$data_dir/ma-veille.db"*
    else
        failed=1
    fi
    drive=""
done
echo "work directory: $work"
exit $failed
