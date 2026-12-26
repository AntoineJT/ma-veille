---
name: run-app
description: Run ma-veille for real — the release daemon and the release TUI, driven by a script in isolated HOMEs against locally served feeds — and check what a user sees (sources, help, Add Feed, a feed fetched, a Homebrew formula reported, keys, quitting). Use when a change must be shown to work in the app and not only in `cargo test` — before a release, after a dependency update, or when asked to « teste l'appli », « vérifie que ça marche bien », « lance l'appli ». Not for unit tests (`cargo test`) nor code review.
---

`cargo test` checks functions and the daemon's wiring; it never looks at the TUI's screen. This
runs both binaries the way a user does and reads the screen through a terminal emulator.
Requires python3, sqlite3, curl, and the network to install `pyte` unless `APP_TEST_VENV` names
a venv that has it. On Windows, whose terminals it cannot drive, run it in WSL: it then tests
the Linux app, and the CI's `test-windows` job what is specific to Windows. Delete the printed work directory after
reporting, unless a `KO` still needs its screens.

## Run

```bash
tests/e2e/run.sh            # both scenarios, builds --release first
tests/e2e/run.sh upgrade    # one scenario
```

`upgrade` is what an existing user gets after upgrading (a read-only copy of their database),
`fresh` what `brew install` gives; the script's header has the options and exit codes. It never
touches the user's config, database or Homebrew installation. Exit 2 means the test could not
run: fix what it names rather than reading it as an app bug. On a `KO`, read
`<work>/<scenario>/screens/` and `daemon.err` before concluding anything.

## When a check fails

Decide from the saved screen and the daemon log whether the app or the test is wrong, and say
which. A message the TUI shows only briefly is looked for in every frame, not only in the last
screen. A new behaviour gets a new check in `tests/e2e/drive.py`, in the scenario where a user
meets it; a check that is wrong is fixed in the same change, with the reason in the report.

## Report

The `SUMMARY` lines, each `KO` with what the screen or the log showed, and anything seen on the
screens that no check covers (a cut-off label, a wrong count).
