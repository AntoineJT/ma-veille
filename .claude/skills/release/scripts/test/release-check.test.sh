#!/usr/bin/env bash
# Suite for release-check.sh: every refusal before the gate starts, then the per-commit gate
# on small crates with no dependency. The rest (deny, notices, app test) is proven by running
# it on the real repo.
# Usage: bash release-check.test.sh   — prints one line per case, exits 1 on a failure.
set -u
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR
script="$(cd "$(dirname "$0")/.." && pwd)/release-check.sh"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fail=0
expect() { # $1 name, $2 wanted exit, $3 text the stderr must hold, then the command
    local name=$1 want=$2 text=$3; shift 3
    local out code
    out=$("$@" 2>&1); code=$?
    if [[ "$code" -eq "$want" ]] && { [[ -z "$text" ]] || printf '%s' "$out" | grep -qF -- "$text"; }; then
        echo "ok   $name"
    else
        echo "FAIL $name — exit $code, output: $out"; fail=1
    fi
}
repo="$tmp/repo"; mkdir -p "$repo"
git -C "$repo" init -q -b main
git -C "$repo" -c user.name=t -c user.email=t@t commit -q --allow-empty -m init
echo a > "$repo/f"; git -C "$repo" add f
git -C "$repo" -c user.name=t -c user.email=t@t commit -q -m f

expect "unknown argument is refused" 2 "unknown argument: --bogus" bash -c "cd '$repo' && bash '$script' --bogus"
expect "--from without a value is bad usage" 2 "--from needs a value" bash -c "cd '$repo' && bash '$script' --from"
expect "outside a git repository is refused" 2 "" bash -c "cd '$tmp' && bash '$script'"
expect "no v* tag and no --from is refused" 2 "no v* tag: pass --from REF" bash -c "cd '$repo' && bash '$script'"
expect "an unknown --from is refused before any check" 2 "unknown ref: nosuchref" bash -c "cd '$repo' && bash '$script' --from nosuchref --skip-app"
echo b > "$repo/f"
expect "uncommitted tracked change is refused" 2 "uncommitted changes" bash -c "cd '$repo' && bash '$script' --from HEAD"
expect "a refusal leaves no worktree behind" 0 "" bash -c "[ \$(git -C '$repo' worktree list | wc -l) -eq 1 ]"

# A deny-by-default clippy lint is an error, not a warning: the gate counted warnings
# only, so the commit passed. A minimal crate (no deps) makes this case quick.
crate="$tmp/crate"; mkdir -p "$crate/src"
git -C "$crate" init -q -b main
printf '[package]\nname = "gatecase"\nversion = "0.1.0"\nedition = "2021"\n' > "$crate/Cargo.toml"
printf 'fn main() {\n    println!("hi");\n}\n' > "$crate/src/main.rs"
git -C "$crate" add -A; git -C "$crate" -c user.name=t -c user.email=t@t commit -q -m base
git -C "$crate" -c tag.gpgsign=false tag v0.0.0   # the user may sign tags by default
printf 'fn main() {\n    let x = std::env::args().count();\n    if x == x {\n        println!("always");\n    }\n}\n' > "$crate/src/main.rs"   # clippy::eq_op, deny by default; no rustc warning
git -C "$crate" -c user.name=t -c user.email=t@t commit -q -am "deny lint"
out=$(cd "$crate" && bash "$script" --skip-app 2>&1)   # builds in $crate/target/release-check
if printf '%s' "$out" | grep -q "^KO .*deny lint.*clippy error"; then
    echo "ok   a clippy error fails the commit"
else
    echo "FAIL clippy error — output: $out"; fail=1
fi
# That crate has neither the screenshots tool nor the test on the real Homebrew cache: a
# check whose target was moved or renamed must fail, not pass as "not on this branch yet".
names=("README screenshots")
if [[ -d "$HOME/Library/Caches/Homebrew/api" ]]; then names+=("real Homebrew cache test")
else echo "skip missing real-cache test: no Homebrew cache here"; fi
for name in "${names[@]}"; do
    if printf '%s' "$out" | grep -q "^KO .*$name"; then
        echo "ok   a missing check target is a KO: $name"
    else
        echo "FAIL missing check target ($name) — output: $out"; fail=1
    fi
done

# A stale Cargo.lock: cargo rewrote it in the gate's tree, the next checkout aborted on that
# change, and the next commit passed on the code of the one before.
lock="$tmp/lock"; mkdir -p "$lock/src"
commit() { git -C "$lock" add -A; git -C "$lock" -c user.name=t -c user.email=t@t commit -q -m "$1"; }
manifest() { printf '[package]\nname = "lockcase"\nversion = "%s"\nedition = "2021"\n' "$1" > "$lock/Cargo.toml"; }
git -C "$lock" init -q -b main; echo /target > "$lock/.gitignore"
manifest 0.1.0; echo 'fn main() {}' > "$lock/src/main.rs"
(cd "$lock" && cargo generate-lockfile --offline --quiet); commit base
git -C "$lock" -c tag.gpgsign=false tag v0.0.0
manifest 0.2.0; commit "stale lock"
(cd "$lock" && cargo generate-lockfile --offline --quiet)
printf 'fn main() {}\n\n#[test]\nfn fails() {\n    panic!();\n}\n' > "$lock/src/main.rs"; commit "failing test"
out=$(cd "$lock" && bash "$script" --skip-app 2>&1)
if printf '%s' "$out" | grep -q "^KO .*stale lock — .*Cargo.lock"; then
    echo "ok   a stale Cargo.lock fails its commit"
else
    echo "FAIL stale Cargo.lock — output: $out"; fail=1
fi
if printf '%s' "$out" | grep -q "^KO .*failing test — tests"; then
    echo "ok   the commit after a stale Cargo.lock is tested on its own code"
else
    echo "FAIL commit after a stale Cargo.lock — output: $out"; fail=1
fi
exit $fail
