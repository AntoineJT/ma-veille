#!/usr/bin/env bash
# Pre-release gate for ma-veille. Read-only on the working tree: every check runs in a
# temporary detached worktree, removed at the end. Checks: (1) each commit since REF —
# cargo fmt --check, clippy (an error, or a warning REF did not have, fails), cargo test, and
# a Cargo.lock that cargo leaves as it is;
# (2) cargo deny check; (3) THIRD-PARTY-NOTICES.md against Cargo.lock; (4) the README
# screenshots against what the TUI draws; (5) the ignored real_homebrew_cache test; (6) the
# run-app end-to-end test.
#
# Usage: release-check.sh [--from REF] [--skip-app]
#   --from      first commit excluded from the per-commit gate (default: the latest v* tag)
#   --skip-app  do not run the end-to-end app test (run-app skill)
# Prints `HEAD vs origin/main: ahead A, behind B` (no fetch), one OK/KO line per check,
# then `gated: N commit(s) since REF`. Exits 1 when a
# check fails, 2 on bad usage, an unknown ref, a dirty tree or no clippy. Needs cargo-deny and
# cargo-about (a missing one is a KO naming it).
set -uo pipefail

from="" skip_app=0
while [[ $# -gt 0 ]]; do
    case "$1" in
        --from) [[ $# -ge 2 ]] || { echo "--from needs a value" >&2; exit 2; }; from=$2; shift 2 ;;
        --skip-app) skip_app=1; shift ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
repo=$(git rev-parse --show-toplevel) || exit 2
cd "$repo" || exit 2
if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
    echo "the working tree has uncommitted changes: commit or set them aside first" >&2
    exit 2
fi
# Fixed now: a commit made during the run must not slip into the checks unseen.
head=$(git rev-parse HEAD) || exit 2
from=${from:-$(git describe --tags --abbrev=0 --match 'v*' 2>/dev/null)} || true
if [[ -z "$from" ]]; then echo "no v* tag: pass --from REF" >&2; exit 2; fi
if ! git rev-parse -q --verify "$from^{commit}" >/dev/null; then
    echo "unknown ref: $from" >&2; exit 2
fi
if lr=$(git rev-list --left-right --count "$head...origin/main" 2>/dev/null); then
    echo "HEAD vs origin/main: ahead ${lr%%[[:space:]]*}, behind ${lr##*[[:space:]]} (as last fetched)"
else
    echo "HEAD vs origin/main: unknown (no origin/main)"
fi
here=$(cd "$(dirname "$0")" && pwd)
app_test="$here/../../run-app/scripts/app-test.sh"

failed=0
report() { # $1: OK|KO, $2: text
    printf '%-3s %s\n' "$1" "$2"
    [[ "$1" = KO ]] && failed=1
    return 0
}

tmp=$(mktemp -d "${TMPDIR:-/tmp}/ma-veille-release.XXXXXX")
wt="$tmp/tree"
git worktree add --quiet --detach "$wt" "$head" || exit 2
trap 'git -C "$repo" worktree remove --force "$wt" >/dev/null 2>&1; rm -rf "$tmp"' EXIT
export CARGO_TARGET_DIR="$repo/target/release-check"

# 1. Every commit since the last release builds, is formatted, lints and passes its tests.
#    Clippy warnings are compared with the base commit: only new ones fail.
# Prints the warning count, then `error` when clippy failed: a deny-by-default lint is an
# error that stops compiling, and `cargo test` does not run clippy lints.
clippy_run() {
    local out code
    out=$(cargo clippy --all-targets --quiet 2>&1); code=$?
    printf '%s\n' "$out" | grep -c '^warning' || true
    [[ "$code" -eq 0 ]] || echo error
}
# --force: cargo rewrites a stale Cargo.lock, and that change would abort the next checkout.
go_to() { git -C "$wt" checkout --force --quiet --detach "$1"; }
go_to "$from" || exit 2
base_warnings=$(cd "$wt" && clippy_run | head -1)
commits=$(git rev-list --reverse "$from..$head")
if ! cargo clippy --version >/dev/null 2>&1; then
    echo "clippy is not installed: rustup component add clippy" >&2; exit 2
fi
for c in $commits; do
    subject=$(git log -1 --format='%h %s' "$c" | cut -c1-60)
    go_to "$c" || { report KO "$subject — cannot be checked out"; continue; }
    problems=()
    (cd "$wt" && cargo fmt --check >/dev/null 2>&1) || problems+=("fmt")
    clippy=$(cd "$wt" && clippy_run)
    w=$(printf '%s\n' "$clippy" | head -1)
    printf '%s\n' "$clippy" | grep -qx error && problems+=("clippy error")
    [[ "$w" -gt "$base_warnings" ]] && problems+=("clippy +$((w - base_warnings)) warning(s)")
    (cd "$wt" && cargo test --quiet >/dev/null 2>&1) || problems+=("tests")
    git -C "$wt" diff --quiet -- Cargo.lock || problems+=("stale Cargo.lock")
    if [[ ${#problems[@]} -eq 0 ]]; then report OK "$subject"; else report KO "$subject — ${problems[*]}"; fi
done

gated=$(printf '%s\n' $commits | grep -c . || true)
if [[ "$gated" -eq 0 ]] && [[ "$head" != "$(git rev-parse "$from^{commit}")" ]]; then
    report KO "no commit between $from and HEAD: is $from ahead of HEAD?"
fi

go_to "$head" || exit 2

# 2. Dependencies: advisories, licences, bans, sources.
if ! command -v cargo-deny >/dev/null; then
    report KO "cargo deny not installed: mise install cargo-deny"
elif (cd "$wt" && cargo deny check >"$tmp/deny.log" 2>&1); then
    report OK "cargo deny check"
else
    report KO "cargo deny check — $(grep -E '^error' "$tmp/deny.log" | head -3 | tr '\n' ' ')"
fi

# 3. Third-party notices match Cargo.lock.
if ! command -v cargo-about >/dev/null; then
    report KO "cargo about not installed: mise install github:EmbarkStudios/cargo-about"
elif (cd "$wt" && cargo about generate THIRD-PARTY-NOTICES.md.hbs -o "$tmp/notices.md" 2>/dev/null) \
    && cmp -s "$wt/THIRD-PARTY-NOTICES.md" "$tmp/notices.md"; then
    report OK "THIRD-PARTY-NOTICES.md is up to date"
else
    report KO "THIRD-PARTY-NOTICES.md is stale: cargo about generate THIRD-PARTY-NOTICES.md.hbs -o THIRD-PARTY-NOTICES.md"
fi

# 4. The README screenshots still show what the TUI draws.
if (cd "$wt" && cargo xtask screenshots --check >"$tmp/shots.log" 2>&1); then
    report OK "README screenshots match the TUI"
else
    # The stale file; else the reason the check could not run.
    why=$(grep -m1 '^stale' "$tmp/shots.log")
    report KO "README screenshots — ${why:-$(grep -m1 '^error' "$tmp/shots.log")}; see: cargo xtask screenshots --check"
fi

# 5. The Homebrew assumptions hold against this machine's real cache.
if [[ -d "$HOME/Library/Caches/Homebrew/api" ]]; then
    if (cd "$wt" && cargo test --quiet -- --ignored real_homebrew_cache >"$tmp/brew.log" 2>&1) \
        && grep -q 'test result: ok. [1-9]' "$tmp/brew.log"; then
        report OK "real Homebrew cache test"
    else
        report KO "real Homebrew cache test — see: cargo test -- --ignored real_homebrew_cache"
    fi
else
    report KO "no Homebrew cache on this machine: the real-cache test cannot run"
fi

# 6. The app, end to end.
#    The run-app script beside this skill, not the checked-out commit's: the gate is the
#    same whatever commit it runs on. Its work directory goes away with $tmp.
if [[ "$skip_app" -eq 0 ]] && [[ ! -x "$app_test" ]]; then
    report KO "end-to-end app test — no run-app skill beside this one: $app_test"
elif [[ "$skip_app" -eq 0 ]]; then
    if (cd "$wt" && cargo build --release --quiet) >"$tmp/app.log" 2>&1 \
        && "$app_test" --bin "$CARGO_TARGET_DIR/release" --work "$tmp/app" >"$tmp/app.log" 2>&1; then
        report OK "end-to-end app test ($(grep -c '^OK' "$tmp/app.log") checks)"
    else
        # KO lines when a check failed; else the reason it could not run (exit 2).
        why=$(grep '^KO' "$tmp/app.log" | head -3 | tr '\n' ' ')
        report KO "end-to-end app test — ${why:-$(tail -1 "$tmp/app.log")}"
        keep="$repo/target/release-check-app"; rm -rf "$keep"; mkdir -p "$keep"
        cp "$tmp/app.log" "$keep/" 2>/dev/null
        for d in "$tmp"/app/*/; do
            s=$(basename "$d")
            [[ -d "$d/screens" ]] && cp -R "$d/screens" "$keep/$s-screens"
            [[ -f "$d/daemon.err" ]] && cp "$d/daemon.err" "$keep/$s-daemon.err"
        done
        echo "    log, screens and daemon logs: target/release-check-app/"
    fi
fi

echo "gated: $gated commit(s) since $from"
exit $failed
