// Conventional commits: each commit subject becomes a line of the release
// notes (cliff.toml), grouped by its type. One rule more: a subject says what
// changes, not the work step behind it, which tells their reader nothing.

const WORK_STEPS = [
  /\b(?:review|pr) (?:fixes|feedback|comments|findings|follow-?ups?)\b/i,
  /\baddress(?:es|ed|ing)? (?:the )?(?:code )?(?:review|feedback|comments)\b/i,
  /\b(?:after|from|following) (?:the |a )?(?:code )?review$/i,
  /\b(?:various|misc(?:ellaneous)?|small|minor) (?:fixes|changes|improvements|tweaks)$/i,
  /^(?:fix(?:es)?|changes|updates?|cleanup|wip)$/i,
  /\bwip\b/i,
];

const describesChange = ({ subject }) => {
  const step = WORK_STEPS.map((words) => words.exec(subject ?? "")?.[0]).find(Boolean);
  return [!step, `"${step}" names a work step: say what the commit changes`];
};

export default {
  extends: ["@commitlint/config-conventional"],
  plugins: [{ rules: { "subject-describes-change": describesChange } }],
  rules: { "subject-describes-change": [2, "always"] },
};
