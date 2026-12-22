---
name: release
description: Prepare a ma-veille release — gate every commit since the last tag, check dependencies, notices, the README screenshots, the real Homebrew cache and the app end to end, bump the version, tag it, then update the Homebrew tap's formula. Use when asked to « prépare la release », « sors la 0.3.0 », « on peut releaser ? », « bump la version », or to check that main is releasable. Not for publishing the Homebrew tap alone before a tag exists.
---

A release is a version-bump commit plus an annotated `vX.Y.Z` tag on `main`, then the formula
of the tap `antoinejt/ma-veille` (repository `homebrew-ma-veille`) pointing at that tag's source
archive. Pushing is the user's: prepare everything, then hand over the exact commands.

## 1. Gate

On `main`, up to date with `origin/main`, nothing uncommitted:

```bash
git fetch -q origin   # so that the gate's behind count is current
.claude/skills/release/scripts/release-check.sh   # since the latest v* tag; cargo runs per commit: run it in the background
```

What it checks is in its header. Every line must be `OK`, and its first line must say `behind
0`. `gated: 0` with every line `OK` means nothing to release: say so and stop. Asked only
whether main can be released, report the gate and stop there. A `KO` is fixed in its own commit
before going on, never waived: a failing advisory either gets a fix or an `ignore` in
`deny.toml` with its reason, and that choice is the user's. A `KO` on a past commit that a later
one fixes (a new toolchain lint, say) goes to the user, who decides; `--from <later commit>`
records the waiver. Never rewrite pushed history.

## 2. Version

Ask the user for the version unless they gave it; propose one from the changes since the last
tag (`git log --oneline <last tag>..`): while in 0.x, a new feature or a behaviour change bumps
the minor, fixes only the patch.

## 3. Bump and tag

```bash
# version = "X.Y.Z" in Cargo.toml, then let cargo refresh Cargo.lock
cargo check --quiet
# the notices name ma-veille's own version: stale ones would fail the next gate
cargo about generate THIRD-PARTY-NOTICES.md.hbs -o THIRD-PARTY-NOTICES.md
git status --short   # exactly Cargo.toml, Cargo.lock, THIRD-PARTY-NOTICES.md
git commit -am "chore(release): X.Y.Z" --trailer "Co-Authored-By: …"   # as the session's attribution says
git tag -a vX.Y.Z -m "ma-veille X.Y.Z" -m "$(git log --format='- %s' <last tag>..HEAD~1)"
```

Run `cargo test` once more on that commit. Then give the user, to run themselves:
`git push origin main vX.Y.Z`. The pushed tag runs the CI, whose last jobs publish the GitHub
Release with notes git-cliff writes from the commits since the previous tag (`cliff.toml`):
preview them before the push with `git cliff --config cliff.toml -- <last tag>..HEAD`, and say
that the release appears once the CI is green.

## 4. Homebrew tap

Only once the tag is pushed and the repository is public (the archive is not downloadable
before). In a clone of the tap (`../homebrew-ma-veille` beside this repository, else
`git clone https://github.com/AntoineJT/homebrew-ma-veille ../homebrew-ma-veille`):

```bash
url="https://github.com/AntoineJT/ma-veille/archive/refs/tags/vX.Y.Z.tar.gz"
t=$(mktemp) && curl -sfL "$url" -o "$t" && shasum -a 256 "$t"   # fails loudly if the tag is not public yet
```

Set `url` and `sha256` in `Formula/ma-veille.rb` (above `license`, the first time), then
`ruby -c` on the file. `brew style` (it installs gems on first use), `brew audit --strict`,
`brew install --build-from-source` and `brew test` change the user's Homebrew installation: ask
before running them, and leave the services to the user. Commit `feat: ma-veille X.Y.Z` with the same attribution trailer as step 3; the user pushes.

## Report

The gate's lines, the version and why, the commit and tag hashes, the commands left to the
user, and the tap's state.
