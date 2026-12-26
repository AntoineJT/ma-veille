---
name: release
description: Prepare a ma-veille release — check the tests, dependencies, notices, the README screenshots, the real Homebrew cache and the app end to end, bump the version, tag it, then update the Homebrew tap's formula. Use when asked to « prépare la release », « sors la 0.3.0 », « on peut releaser ? », « bump la version », or to check that main is releasable. Not for publishing the Homebrew tap alone before a tag exists.
---

A release is a version-bump commit merged into `main`, an annotated `vX.Y.Z` tag on it, then the
formula of the tap `antoinejt/ma-veille` (repository `homebrew-ma-veille`) pointing at that tag's
source archive. `main` takes changes only through pull requests, rebased or squashed. Pushing and
merging are the user's: prepare everything, then hand over the exact commands.

## 1. Gate

On `main`, up to date with `origin/main`, nothing uncommitted:

```bash
git fetch -q origin          # so that the first line's behind count is current
cargo xtask release-check    # several minutes: run it in the background
git log --oneline <last tag>..   # empty: nothing to release, say so and stop
```

What it checks is in the header of `xtask/src/check.rs`. Its first line must say `ahead
0, behind 0`, and every other one `OK`, or `SKIP` for what this system cannot run: tell the user, who
decides whether someone runs the gate on macOS, where nothing is skipped. Asked only whether main can be released, report the gate
and stop there. A `KO` is fixed in its own pull request before going on, never waived: a failing
advisory either gets a fix or an `ignore` in `deny.toml` with its reason, and that choice is the
user's. The `test-each-commit` job checked the commits of each pull request, without blocking its merge. Never rewrite pushed
history.

## 2. Version

Ask the user for the version unless they gave it; propose one from the changes since the last
tag (`git log --oneline <last tag>..`): while in 0.x, a new feature or a behaviour change bumps
the minor, fixes only the patch.

## 3. Bump

```bash
git switch -c release-X.Y.Z
# version = "X.Y.Z" under [workspace.package] in Cargo.toml, then let cargo refresh Cargo.lock
cargo check --quiet
git status --short   # exactly Cargo.toml and Cargo.lock: the notices name no version
git commit -am "chore(release): X.Y.Z" --trailer "Co-Authored-By: …"   # as the session's attribution says
cargo test
git cliff --config cliff.toml -- <last tag>..HEAD   # preview of the notes the CI will publish
```

Show the preview, then give the user, to run themselves, `git push -u origin release-X.Y.Z` and
`gh pr create --fill`. They merge it once its checks pass.

## 4. Tag

Only once merged: the merge gives the commit a new hash, and a tag on the branch's own commit
would publish a release `main` does not hold.

```bash
git fetch -q origin
bump=$(git log -1 --format=%H -E --grep='^chore\(release\): X\.Y\.Z( |$)' origin/main); echo "${bump:?not merged yet}"
git log --format='%h %s' "release-X.Y.Z~1..$bump"   # what the merge added to the gated commit: the bump alone
git tag -a vX.Y.Z "$bump" -m "ma-veille X.Y.Z" -m "$(git log --format='- %s' "<last tag>..$bump~1")"
```

Another commit in that list was not gated: before tagging, run the gate on the bump (`git switch
--detach <bump>`; `behind` may be above 0 here). A `KO` there is fixed by a pull request merged
after the bump: gate and tag that later commit instead. Then the user runs `git push origin vX.Y.Z`, the
tag alone. It starts the CI, whose last jobs publish the GitHub Release: say that it appears
once the CI is green. GitHub may never start the macOS job (`test-macos`), which blocks the release:
once that run has failed, the user runs `gh run rerun <run id> --failed`.

## 5. Homebrew tap

Only once the tag is pushed (the archive does not exist before). In a clone of the tap
(`../homebrew-ma-veille` beside this repository, else `git clone
https://github.com/AntoineJT/homebrew-ma-veille ../homebrew-ma-veille`):

```bash
url="https://github.com/AntoineJT/ma-veille/archive/refs/tags/vX.Y.Z.tar.gz"
t=$(mktemp) && curl -sfL "$url" -o "$t" && { sha256sum "$t" || shasum -a 256 "$t"; }   # fails if the tag is not pushed yet
```

Set `url` and `sha256` in `Formula/ma-veille.rb`, and check that `install` builds each program's
crate, as `cargo install` refuses the workspace's root:

```ruby
system "cargo", "install", *std_cargo_args(path: "crates/tui")
system "cargo", "install", *std_cargo_args(path: "crates/daemon")
```

Without Homebrew on this machine, stop there: the tap's CI installs and tests the formula on its
pull request. With it, `ruby -c` on the file. `brew style` (it installs gems on first use), `brew audit --strict`,
`brew install --build-from-source` and `brew test` change the user's Homebrew installation: ask
before running them, and leave the services to the user. Commit
`feat: ma-veille X.Y.Z` with the same attribution trailer as step 3; the user pushes.

## Report

The gate's lines, the version and why, the commit and tag hashes, the commands left to the
user, and the tap's state.
