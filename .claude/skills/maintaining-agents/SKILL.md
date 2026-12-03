---
name: maintaining-agents
description: >
  Keep the agent docs (root and per-crate AGENTS.md, docs/ARCHITECTURE.md, the skills) in sync with
  the code and inside their size caps. Use after adding or removing a crate, folder, or source file,
  when a doge-guards test fails, or when an agent doc feels stale or bloated. AGENTS.md is the single
  source of project instructions for every agent tool, so keeping it accurate keeps all of them right.
---

# Maintaining the agent docs

Keep the agent docs accurate and lean. Every line is loaded into future prompts, so it must be true,
in the right file, and worth its place. The root `AGENTS.md` loads every session (Codex caps root plus
nested files at 32 KiB, and Gemini loads nested files too), so crate detail goes into the crate's own
`AGENTS.md`.

## When to run

- A **crate** was added or removed in `crates/`, or a **folder or file** inside a crate's `src/`.
- A repo-root folder was added or removed (`examples/`, `docs/`, `scripts/`, …).
- A `doge-guards` test fails.
- A doc feels out of sync with the code, or close to its size cap.

## What belongs where

| File | Holds | Never |
| --- | --- | --- |
| Root `AGENTS.md` | Priorities, hard rules, task routing, the crate map, conventions, verify, releases | Crate internals, feature behaviour, lists other docs own |
| `crates/<crate>/AGENTS.md` | `## Layout` (every `src/` entry) and the rules specific to that crate | Behaviour the code or tests already say |
| `docs/ARCHITECTURE.md` | §0 where does X go, the crates and their dependencies, §7 contract, §8 maintenance | Language semantics, CLI behaviour |
| `docs/*.md` (other) | The language spec; each list lives in exactly one owner doc (ARCHITECTURE §0) | Copies of another doc's list |
| `.agents/skills/<name>/` | Task playbooks, self-contained | Rules that belong in `AGENTS.md` |

Everywhere: one short sentence per fact, saying where it lives and what it is for. Describe the
current state only; the `history_words` guards reject history and roadmap phrasing in docs and Rust comments.

## Workflow

### 1. Run the guards

```sh
cargo test -p doge-guards --locked
```

Each failure names the owner file and the fix: a layout entry missing or stale, a list that drifted
from the code, a broken path or link, a skill mirror out of step, a doc over its size cap. Follow the
message; it is the checklist.

### 2. Diff folders against the docs

Glob the folder layer, then compare it with the root crate map and each crate's `## Layout`:

```
crates/*/            (which crates exist)
crates/*/src/*       (files and folders inside each crate)
*/                   (repo root: examples/, docs/, scripts/, …)
```

Find entries that are new, gone, renamed, or whose purpose changed.

### 3. Update the right file

- **New or removed crate:** one row in the root `## Crate map` (folder level, a dozen words at most),
  a `crates/<crate>/AGENTS.md` shaped like the others (`## Layout` + `## Rules specific to this
  crate`), its row in `docs/ARCHITECTURE.md` §3, and its `DEPENDENCY_MATRIX` entry (owner's approval).
- **New, moved, or removed file or folder in a crate:** that crate's `## Layout`. A folder's bullet
  names each file in it; `stdlib/<module>.rs` covers one file per stdlib module.
- **A repo-root folder:** the root crate map.
- Leave every other line alone unless the guard or a false statement requires a change.

### 4. At a size cap: trim first

1. Remove how-it-works text the code and its tests already carry.
2. Remove a fact another doc owns; link to that doc instead.
3. Remove history and plans; an open plan is a GitHub issue.
4. Wrap prose lines over 240 characters without changing words, never inside backticks.

Raising a `TEXT_BYTES` entry, a limit, or a ratchet ceiling needs the owner's approval. Allowlists and
counters only shrink: fix the offender instead of adding an entry.

### 5. Mirror the skills

`.agents/skills/` is canonical; `.claude/skills/` is a byte-identical mirror (plus the Claude-only
`skill-creator`). After editing a skill:

```sh
cp -r .agents/skills/<skill> .claude/skills/
```

Delete a mirrored file whose original is gone.

### 6. Verify and report

Re-run `cargo test -p doge-guards --locked`. Report compactly: crates, folders, or files added or
removed, doc lines changed, what was trimmed, and anything that needs the owner's decision. Do not
print a full diff.

## Rules

- **Never add changelogs or task notes**: git tracks history.
- **Never restructure a doc**: add, correct, or remove specific lines; section numbers are referenced
  from other docs and guard messages.
- **Check a statement in the code** before you write or keep it.
- A shared rule goes into the root `AGENTS.md` only; `.claude/CLAUDE.md` imports it, so never copy it
  there.
