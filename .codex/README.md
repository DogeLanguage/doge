# Codex setup for Doge

This repo is configured for [Codex](https://developers.openai.com/codex/) with a two-model flow:
**Sol plans, Luna executes.** All shared project rules live in the root [`AGENTS.md`](../AGENTS.md);
this file is the Codex runbook.

## What's here

| File | Role |
| --- | --- |
| `../AGENTS.md` | Single source of project instructions. Codex loads it every session (root + any `AGENTS.md` from cwd up to root); nested `crates/*/AGENTS.md` load when you work in that crate. |
| `config.toml` | Project-local defaults and sandbox policy. |
| `user-config.template.toml` | The `planner` (Sol) and `executor` (Luna) profiles to merge into the user-level Codex config. |
| `PLAN.template.md` | The shape Sol fills in when producing a plan. |
| `plan.md` | The handoff artifact Sol writes and Luna reads. Gitignored: it's per-task scratch. |
| `../.agents/skills/` | The project skills, which Codex triggers on its own. |

## Planner → executor workflow

- **Sol, planner and orchestrator** (`gpt-5.6-sol`): the default startup model and
  `codex -p planner "<task>"`. Explores, resolves design decisions, and writes a precise
  `.codex/plan.md` (files to touch, exact edits, tests, verify commands). **Sol writes only
  `.codex/plan.md`, no source edits.**
- **Luna, executor** (`gpt-5.6-luna`, high reasoning): `codex -p executor "execute .codex/plan.md"`.
  Follows the plan step by step and runs the verify commands. Luna does not re-explore or re-design:
  if the plan is wrong or incomplete, it stops and hands back to Sol rather than improvising.

The plan is the contract: the frontier model reasons once, the fast model executes against a spec. A
vague plan wastes both, so fill every section of `PLAN.template.md` (files, reuse, tests, verify,
hand-back conditions).

## One-time setup

1. **Trust the project** so `.codex/config.toml` and the project skills load. On your first `codex` run in
   this directory, choose to trust it when prompted, or add to `~/.codex/config.toml`:

   ```toml
   [projects."<repo path>"]
   trust_level = "trusted"
   ```

2. **Install the profiles**: copy the two `[profiles.*]` tables from
   `.codex/user-config.template.toml` into `~/.codex/config.toml`. Codex deliberately ignores
   profiles in project-local configuration.

3. **Confirm the setup:** `codex -p planner --version` and `codex -p executor --version` run without a
   config error. `codex doctor` should show no unsupported project-local configuration warning.

## The loop

```bash
# 1. Sol plans. High-reasoning frontier model. Writes .codex/plan.md, no source edits.
codex -p planner "add a strings.starts_with(s, prefix) member"

# 2. Review .codex/plan.md yourself. It's the contract: fix it here, not mid-execution.

# 3. Luna executes the plan. High-reasoning executor, runs the verify commands.
codex -p executor "execute .codex/plan.md"
```

- Plain `codex "<task>"` starts with Sol (`gpt-5.6-sol`, high) as the planner and orchestrator.
  Use the `executor` profile for Luna (`gpt-5.6-luna`, high) when delegating implementation work.
- Non-interactive / scripted: `codex exec -p executor "execute .codex/plan.md"`.
- Reviews: `codex review` (or the `/codex:review` Claude Code plugin command).
