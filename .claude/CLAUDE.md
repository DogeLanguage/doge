# Doge: project instructions

The project instructions live in the repo-root **[`AGENTS.md`](../AGENTS.md)**, the single source of
truth for every agent tool. It is imported below, so everything in it applies here verbatim; do not
duplicate rules into this file. Edit `AGENTS.md`, never fork the two.

@../AGENTS.md

## Claude Code specifics

- Project skills are mirrored byte for byte from `.agents/skills/` into `.claude/skills/` and invoked
  with the Skill tool or `/<name>`. Edit the `.agents/skills/` copy, then
  `cp -r .agents/skills/<name> .claude/skills/`; the `skills_are_mirrored` guard checks the two match.
  The one exception is `skill-creator`, a vendored Claude-only skill with no `.agents` original.
