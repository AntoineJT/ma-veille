#!/usr/bin/env bash
# Suite for app-test.sh: argument handling. The scenarios themselves are proven by
# running app-test.sh against the real binaries (it builds them, so it is slow).
# Usage: bash app-test.test.sh   — prints one line per case, exits 1 on a failure.
set -u
script="$(cd "$(dirname "$0")/.." && pwd)/app-test.sh"
fail=0
out=$(bash "$script" --bogus 2>&1); code=$?
if [[ "$code" -eq 2 ]] && printf '%s' "$out" | grep -qF "unknown argument: --bogus"; then
    echo "ok   unknown argument is refused with exit 2"
else
    echo "FAIL unknown argument — exit $code, output: $out"; fail=1
fi
out=$(bash "$script" --work 2>&1); code=$?
if [[ "$code" -eq 2 ]] && printf '%s' "$out" | grep -qF -- "--work needs a value"; then
    echo "ok   an option without its value is bad usage, exit 2"
else
    echo "FAIL option without value — exit $code, output: $out"; fail=1
fi
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
out=$(bash "$script" upgrade --bin /nonexistent/bin --db /nonexistent/x.db --work "$work/a" 2>&1); code=$?
if [[ "$code" -eq 2 ]] && printf '%s' "$out" | grep -qF "no database at --db /nonexistent/x.db"; then
    echo "ok   a --db that does not exist is refused with exit 2"
else
    echo "FAIL missing --db — exit $code, output: $out"; fail=1
fi
mkdir -p "$work/foreign"; touch "$work/foreign/keep"
out=$(bash "$script" upgrade --bin /nonexistent/bin --work "$work/foreign" 2>&1); code=$?
if [[ "$code" -eq 2 ]] && printf '%s' "$out" | grep -qF "not made by app-test.sh" && [[ -f "$work/foreign/keep" ]]; then
    echo "ok   a non-empty --work it did not make is refused, untouched"
else
    echo "FAIL foreign --work — exit $code, output: $out"; fail=1
fi
out=$(bash "$script" upgrade --bin /nonexistent/bin --work "$work/b" 2>&1); code=$?
if [[ "$code" -eq 2 ]] && printf '%s' "$out" | grep -qF "no executable /nonexistent/bin/ma-veille" && [[ ! -d "$work/b/venv" ]]; then
    echo "ok   missing binaries are refused with exit 2 before any setup"
else
    echo "FAIL missing binaries passed — output: $out"; fail=1
fi

# A TUI that dies at once must give a KO, not a traceback, and must not leave the
# daemon running: it is orphaned forever and holds the caller's pipe open.
# Needs pyte: runs only when APP_TEST_VENV names a venv that has it (no network here).
venv=${APP_TEST_VENV:-}
if [[ -n "$venv" ]] && "$venv/bin/python" -I -c "import pyte" 2>/dev/null; then
    fake="$work/fakebin"; mkdir -p "$fake"
    printf '#!/bin/sh\n[ "$1" = --version ] && { echo "ma-veille 9.9.9"; exit 0; }\nexit 3\n' > "$fake/ma-veille"
    printf '#!/bin/sh\necho $$ > "$HOME/fake-daemon.pid"\nexec sleep 300\n' > "$fake/ma-veille-daemon"
    chmod +x "$fake/ma-veille" "$fake/ma-veille-daemon"
    out=$(bash "$script" fresh --bin "$fake" --work "$work/crash" 2>&1); code=$?
    pid=$(cat "$work/crash/fresh/fake-daemon.pid" 2>/dev/null)
    if [[ "$code" -eq 1 ]] && printf '%s' "$out" | grep -q "^KO .*TUI exited" \
        && printf '%s' "$out" | grep -q "^SUMMARY fresh" && [[ -n "$pid" ]] && ! kill -0 "$pid" 2>/dev/null \
        && ! pgrep -f "http.server .*--directory $work/crash/www" >/dev/null; then
        echo "ok   a TUI that exits early is a KO; the daemon and the feed server are stopped"
    else
        [[ -n "$pid" ]] && kill "$pid" 2>/dev/null
        echo "FAIL early TUI exit — exit $code, daemon $pid alive: $(kill -0 "$pid" 2>/dev/null && echo yes || echo no), output: $out"; fail=1
    fi
else
    echo "skip early TUI exit: set APP_TEST_VENV to a venv with pyte"
fi
exit $fail
