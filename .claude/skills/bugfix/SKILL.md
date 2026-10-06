---
name: bugfix
description: Fix a bug with mandatory regression tests — reproduce it for real, state a root cause that explains every case, write test(s) that fail on the current code, apply minimal fix, run tests, report with the evidence.
---

Fix the bug described in $ARGUMENTS, or the bug implied by the current context if no argument is given.

## Process

1. **Reproduce the bug** — read the relevant files and trace the actual code path to the root cause. Do not guess, and do not stop at a mental reproduction: confirm the failure for real, with a failing test, by running the binary, or — when the bug comes from an external format (Homebrew cache, a feed) — against the real data, not only against fixtures you wrote.
   - Vary one condition at a time to find the **minimal reproduction** (the shortest steps that trigger it every time) and its **extent** (the conditions under which it occurs, and those shown not to matter). For an intermittent bug, give the observed rate (`3/10`), not "sometimes".
   - When the symptom depends on timing (FSEvents, the brew debounce, the RSS poller's `Notify`), classify it from a timeline of events, never from a single observation.

2. **State the root cause** — one sentence with `file:line`, then the mechanism: why the minimal reproduction reaches that line, and why the cases that do not reproduce do not. A cause that does not explain the negative cases is not the cause.

3. **Write the regression test(s) first** — this step is mandatory and must not be skipped.
   - Write each test at the lowest layer that reproduces the bug faithfully: a unit test in the affected file's `#[cfg(test)] mod tests` when the cause is observable in the logic; an end-to-end test in `tests/` (see `tests/daemon.rs`) when the bug only exists in the running binary.
   - Run them: they must fail, for the bug's reason (read the assertion message). A test that fails because of a typo or a missing fixture, or that passes before the fix, proves nothing.
   - Once a test has failed for the bug's reason, it stays as it is until it passes: no major change to it, and no change at all without a justification given in the report (e.g. a signature the fix had to change). Never weaken an assertion or drop a case to get to green.
   - Each test name must clearly state what behaviour is being asserted, not what was broken (e.g. `next_source_skips_trailing_header`, not `test_bug_fix`).
   - Include a short comment above the test referencing the regression (e.g. `// Regression: old code did X which caused Y`).

4. **Fix the root cause** — make the minimal change that corrects the behaviour. Do not refactor, clean up unrelated code, or add features.
   - Never hide the symptom instead: no retry, no swallowed error, no silent fallback to an empty value, and no such "safety net" beside the real fix either. Once the cause is fixed it guards nothing, and on a future regression it turns a visible defect into a silent one.
   - **If the fix uncovers another case** of the same symptom outside the extent found in step 1: measure it, tell the user whether the fix covers it, and before widening the fix give it its own regression test, seen failing as in step 3.

5. **Run the tests** — run `cargo test` and confirm the new tests now pass, along with all the others.

6. **Update the docs** — if the fix changes documented behaviour or lifts a documented limitation, invoke the `/update-docs` skill.

7. **Commit, when asked** — test and fix together in one `fix(<scope>): …` commit, its body explaining the root cause, so the fix stays revertable as a unit.

8. **Report** — short:
   - **Root cause** — one sentence, `file:line`, and how it was reproduced (minimal reproduction, extent).
   - **Fix** — what changed and why.
   - **Tests** — each regression test's path and name, the assertion message of its failing run, and any change made to it after that run, with its justification.
   - **Validation** — the `cargo test` summary.
