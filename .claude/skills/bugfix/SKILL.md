---
name: bugfix
description: Fix a bug with mandatory regression tests — locate root cause, apply minimal fix, write test(s) that would have caught it, run tests, report.
---

Fix the bug described in $ARGUMENTS, or the bug implied by the current context if no argument is given.

## Process

1. **Locate the bug** — read the relevant files, reproduce the failure scenario mentally, identify the root cause. Do not guess; trace the actual code path.

2. **Fix it** — make the minimal change that corrects the behaviour. Do not refactor, clean up unrelated code, or add features.

3. **Write regression test(s)** — this step is mandatory and must not be skipped.
   - Add one or more tests that would have caught this bug before the fix.
   - The test must fail on the unfixed code and pass after the fix.
   - Place tests in the existing test module for the affected file (`#[cfg(test)] mod tests`).
   - Each test name must clearly state what behaviour is being asserted, not what was broken (e.g. `next_source_skips_trailing_header`, not `test_bug_fix`).
   - Include a short comment above the test referencing the regression (e.g. `// Regression: old code did X which caused Y`).

4. **Run the tests** — run `cargo test` (or the project's test command) and confirm all tests pass, including the new ones.

5. **Report** — one short paragraph: what the root cause was, what was changed, and which test(s) were added.
