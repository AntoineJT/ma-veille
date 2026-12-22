// Conventional commits: each commit subject becomes a line of the release
// notes (cliff.toml), grouped by its type.
export default {
  extends: ["@commitlint/config-conventional"],
};
