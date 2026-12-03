# Doge — agent guide

> A scripting language with Python's ease and Rust's engine: `.doge` scripts transpile to Rust and
> compile to native binaries. Keywords come from doge-speak (`such`, `much`, `wow`, `pls`, `bark`).
> Dynamically typed, indentation-based. `Rc`/`RefCell` runtime — no GC, no `unsafe`.

This is the single source of project instructions, and `.agents/skills/` holds the project skills.
Each tool has a thin adapter: Claude Code imports this file from `.claude/CLAUDE.md` and reads the
skills mirrored into `.claude/skills/`; Gemini reads it through `.gemini/settings.json`; Codex reads it
directly (its planner/executor runbook is `.codex/README.md`). Per-crate detail lives in each crate's
own `AGENTS.md`, loaded only when you work in that crate, so keep this root file lean.

## Priorities

When two valid approaches conflict, decide in this order:

1. **Safety (rules 1, 2, 11):** never panic or abort on a user program, never leak Rust, no `unsafe`.
2. **Honest checks and spec parity:** docs say what the code does, and both engines behave identically.
3. **Clean architecture:** one home per concern, thin codegen.
4. **Readability.**
5. **Implementation effort**, last by a wide margin.

## Do this first — task routing

| If the task involves… | First… |
| --- | --- |
| Feature work — "add/implement/build/create/extend/refactor" | Use the **function-index** skill before reading code |
| Where new code belongs | `docs/ARCHITECTURE.md` §0, then the crate map below |
| The language surface — keyword, grammar, operator, type, semantics | Read `docs/SYNTAX.md` + `docs/GRAMMAR.md`; update them in the same change and refresh the **writing-doge** skill if a keyword/stdlib member/CLI behaviour changed |
| Compiler pipeline / crate boundaries | Read `docs/ARCHITECTURE.md`, then the target crate's `AGENTS.md` |
| Error messages / diagnostics | Read `docs/ERRORS.md` — meme framing, precise content |
| Writing a `.doge` program or `examples/*.doge` test | Use the **writing-doge** skill — Python instincts get Doge wrong |
| Adding/removing a crate or folder | Use the **maintaining-agents** skill afterward |
| A guard test fails | Read its message: it names the owner file and the fix |
| Changing a skill | Edit `.agents/skills/<name>`, then mirror it to `.claude/skills/<name>` |

## Hard rules — never break, not even while debugging

1. **No `unsafe`** — not in runtime, generated code, or "temporarily".
2. **The runtime never panics on user-program errors** — every fallible op returns
   `Result<Value, DogeError>` so `pls`/`oh no` can catch it. Panics are for compiler bugs only.
3. **Language-surface changes update `docs/` in the same change** (`SYNTAX`, `GRAMMAR`, `STDLIB`, `CLI`) and the
   **writing-doge** skill when a keyword/stdlib member/CLI command changes. Never let spec drift.
4. **One source of truth for keywords**: the `KEYWORDS` table in `doge-compiler`, read elsewhere
   through `keyword_names()`. Never a second keyword list.
5. **Generated Rust is thin glue** — behaviour lives in `doge-runtime`; codegen only wires calls. If
   codegen emits logic, it belongs in the runtime.
6. **Every language feature ships an `examples/*.doge`** that runs as an integration test — untested
   syntax doesn't exist.
7. **Roadmap items beyond the current milestone are not instructions** — implement only when asked.
8. **Doge errors always carry real info**: `file:line:column` and a caret under the offending range,
   plus a concrete fix hint wherever one exists; an uncaught runtime error also names its type and
   the calls that led there. Never trade clarity for the joke (`docs/ERRORS.md`).
9. **Compile-time checks stay honest** — a check is fully enforced or not shipped; no warnings that lie.
10. **Minimal dependencies**: lexer and parser are hand-written. A new crate dep needs a stated reason
    (the list: `docs/ARCHITECTURE.md` §3).
11. **Rust never leaks to the user** — no rustc output, Rust type names, or Rust panics anywhere a Doge
    user sees. Generated code compiles by construction; a rustc rejection or a panic from generated code
    is a Doge compiler bug, reported as one — never shown raw. The sharp-edges guarantees
    (`crates/doge-runtime/AGENTS.md`) are tested, not aspirational.
12. **Never fan out to sub-agents unless explicitly asked** — do the work in the main thread.
13. **Releases, tags, version bumps, and pushes are user-initiated only** — never run `git tag`, push to
    `main`, force-push, bump the workspace version, or run any `gh release` write command on your own
    initiative. Propose the exact commands and stop. See Releases.

## Domain

- **Keywords:** doge-speak for the statements (`such` declares, `much` introduces parameters, `many`
  defines objects, `wow` closes definitions and ends the script, `pls`/`oh no` try and catch, `bark`
  prints), plus the universal `if`/`for`/`while`/`return` family. The complete list, with the reserved
  words, is `docs/SYNTAX.md` §1.
- **Pipeline:** lexer (indentation-aware, fuses `oh no`) → recursive-descent parser → AST checks → Rust
  codegen → `rustc`/`cargo` build → cached native binary (location: `docs/CLI.md` "Build cache").

Authoritative spec is `docs/` (`README`, `SYNTAX`, `GRAMMAR`, `STDLIB`, `ERRORS`, `ARCHITECTURE`,
`CLI`, `PACKAGING`). When code and docs disagree, that's a bug: fix the mismatch, don't work around it.

## Crate map — one home per concern

Read only the crate relevant to the task; grep before scanning. Each crate has an `AGENTS.md` with its
internal layout.

| Path | Owns |
| --- | --- |
| `crates/doge-runtime/` | What the language *means at runtime* — `Value`, operators, builtins, objects, collection methods, stdlib, concurrency, errors |
| `crates/doge-compiler/` | Turning *source into Rust*: keywords, lexer, parser, AST, checks, diagnostics, builtin and module tables, formatter, completion, codegen |
| `crates/doge-interp/` | *Evaluating the checked AST directly*: the tree-walking interpreter behind `doge repl` and `doge test` |
| `crates/doge-lsp/` | The *language server* behind `doge lsp` — thin glue over `doge-compiler` |
| `crates/dogelang/` | The *user's terminal experience* — the `doge` binary, subcommands, build cache |
| `crates/doge-guards/` | *Keeping the rules honest* — guard tests over sources, manifests, workflows (not published) |
| `scripts/` | Dev scripts — `verify.sh` runs what CI runs |
| `tools/` | Pinned dev tools and their config (jscpd, cargo-about) for CI and `verify.sh` |
| `examples/` | `.doge` programs that double as integration tests (`.out` sibling asserts stdout) |
| `docs/` | Authoritative language spec |
| `editors/`, `brand/` | VS Code integration; logo/brand kit |
| `fuzz/`, `bench/` | Fuzz targets (`scripts/fuzz.sh`, nightly); benchmark programs (`scripts/bench.sh`) |

`check` and `codegen` never depend on each other; what both need lives in `ast`, `builtins`, or
`symbols` (guard `check_codegen_isolated`). A concern never lives in two crates.

## Conventions

- **Rust:** `cargo fmt`, `cargo clippy -D warnings` clean, no `unsafe`, no `unwrap()`/`expect()` outside
  tests (compiler-internal invariants may use `expect("compiler bug: …")`).
- **Naming:** meme words are user-facing (keywords, CLI, errors); internal Rust uses plain names
  (`parse_try_statement`, not `parse_pls`). AST nodes/tokens mirror the keyword they represent.
- **Tests:** unit tests colocated (`#[cfg(test)]`); every feature also gets an `examples/*.doge`.
- **No magic values, no dead code, no half-finished features on main.**
- **Default to zero comments:** names and structure carry meaning. Comment only a genuine *why* the
  next reader would otherwise get wrong. Never: restate the code or the name, narrate history or what
  changed, cite a plan, ticket, or review, add section dividers, or write `Args:`/`Returns:`
  boilerplate.

## Verify — `scripts/verify.sh` (repo root, bash)

Runs what CI runs, in order: fmt → clippy (`-D warnings`) → guards (`cargo test -p doge-guards`) →
dup (pinned jscpd from `tools/jscpd` over `crates/*/src`, limits in `.jscpd/rust.json`) → doc
(`cargo doc`, `-D warnings`, private items) → test (`cargo test --workspace`, incl. the
`examples/*.doge` suite) → optimized (`scripts/test-release.sh`, the suites on a `--release` doge)
→ fuzz (`scripts/fuzz.sh 30`, nightly from `fuzz/rust-toolchain.toml`) → deps (`cargo deny check`,
policy in `deny.toml`) → release (`scripts/package-dry-run.sh` + actionlint + zizmor) → msrv (`cargo test --workspace` on the
`rust-version` toolchain, script builds included) → vscode (`node --test`). Rust is the exact
release `rust-toolchain.toml` pins. Use `--fast` (fmt, clippy, guards) while iterating, `--skip a,b`
to drop stages; `--help` lists them. Run it in full before any push; any failure is a failing build:
fix it in the same change (`cargo fmt --all` fixes fmt). `Cargo.lock` is committed; commit lockfile
updates alongside dep changes.
One example on both engines: `cargo test -p dogelang --test examples -- <name>` (`DOGE_BLESS=1`
rewrites its `.out`).

## Definition of done

- `scripts/verify.sh` green.
- Language surface touched? `docs/` updated (rule 3) and an `examples/*.doge` added (rule 6);
  writing-doge skill refreshed if a keyword/stdlib member/CLI command changed.
- New diagnostics follow `docs/ERRORS.md` style: meme framing, file/line/caret, fix hint.
- Crate/folder added or removed? Ran the **maintaining-agents** skill.

## Ask, don't assume

- A task implying an unsettled **language-design** decision (new syntax, changed semantics) → stop and
  ask. Never invent language surface silently.
- Genuinely split between two sound designs with real trade-offs → ask, don't pick arbitrarily.
- Scope tightly: a bug fix changes the bug, a feature adds the feature. Flag observed debt; don't
  silently fix it. Turn any manual check into an `examples/*.doge` or unit test in the same change.

## Releases

The only sanctioned release: the **user** (never an agent) pushes an annotated tag `vX.Y.Z` on `main`;
`.github/workflows/release.yml` does the rest: guard → CI → draft release → build + attest every
target → publish the crates to crates.io (trusted publishing, `environment: release`; a version
already there is skipped) → upload archives + `SHA256SUMS` → undraft. Never `gh release create`/`edit`
by hand: it bypasses CI and races the workflow's draft. A transient failure: rerun the failed jobs
(already-published crates are skipped, uploads overwrite). A failure that needs a code change: fix
on a branch, merge to `main` via PR, delete the draft; then delete the tag and re-tag the new commit
**only if no crate of that version reached crates.io**, otherwise bump the patch version and tag
that. Owner one-time setup and the full runbook: `CONTRIBUTING.md` § Releasing. Notes: fill
`.github/release-notes-template.md` from `CHANGELOG.md` and hand them to the user; never commit
filled-in notes.
