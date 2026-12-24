---
name: update-docs
description: Update docs/ to reflect a newly added or modified feature. Reads the recent changes, identifies which doc files are affected, and applies targeted updates. Use before committing a user-visible change (a feature, a key, a config key, a theme, the install steps) or a structural one, or when asked to « mets à jour la doc ». Not for a refactor that changes neither what the user sees nor how the parts fit together.
---

Update the project documentation to reflect the feature or change described in $ARGUMENTS, or inferred from the recent code changes if no argument is given.

## Process

1. **Identify what changed** — read the relevant source files or the recent diff. Understand the new or modified behaviour precisely, including edge cases and interactions with existing features.

2. **Determine which docs are affected** — check each file in `docs/`:
   - `docs/features.md` — update for any user-visible feature change: new behaviour, modified interaction, new visual state, session-only vs persistent distinction. Describe what the user sees and the design choices behind it — never the absence of a bug (a fix that restores the behaviour anyone would expect needs no line here), nor internal mechanisms or names such as `DbPoll`.
   - `docs/keybindings.md` — update if a key binding was added, removed or changed
   - `docs/configuration.md` — update if a new config key was added or an existing one changed, with `config.toml.example`, which ships with the app
   - `docs/themes.md` — update if a theme was added, removed or modified
   - `docs/architecture.md` — update only for structural changes (a new component, a changed data flow, a new concurrency pattern). It explains how and why, names the files each part lives in but no type or function, so that it does not go stale; code-level pointers go to `CLAUDE.md`'s key facts
   - `docs/installation.md` — update only if the install or setup process changed
   - `README.md` — a summary: update only a line the change made false (the themes, the main keys, the supported systems)

3. **Apply targeted edits** — edit only the sections that need to change. Do not rewrite unrelated content. Keep the existing tone and structure.

4. **Check the feature interactions table** in `docs/features.md` — add a row only when one feature changes how another behaves (e.g. hiding the filtered source resets the filter). Do not add a row that restates the feature's own section, or that states expected behaviour.

5. **Check the references** — `cargo test -p ma-veille-core --test docs` fails when a page names a file or a function that does not exist (`git add` new files first).

6. **Report** — list each file changed and what was added or updated, in one sentence per file.
