#!/usr/bin/env bash
# Suite for release-check.sh: every refusal before the gate starts. The gate itself
# (cargo per commit, deny, notices, app test) is proven by running it on the real repo.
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
    if [ "$code" -eq "$want" ] && { [ -z "$text" ] || printf '%s' "$out" | grep -qF -- "$text"; }; then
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
exit $fail
