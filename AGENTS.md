# Doge: agent guide

> A scripting language with Python's ease and Rust's engine: `.doge` scripts transpile to Rust and
> compile to native binaries. Keywords come from doge-speak (`such`, `much`, `wow`, `pls`, `bark`).
> Dynamically typed, indentation-based. `Rc`/`RefCell` runtime, no GC, no `unsafe`.

This is the single source of project instructions; `.agents/skills/` holds the project skills.
Adapters: Claude Code imports this file from `.claude/CLAUDE.md`, reads the `.claude/skills/` mirror,
and loads a crate's `AGENTS.md` through `crates/<crate>/CLAUDE.md` when it opens a file there; Gemini
(`.gemini/settings.json`) loads every `AGENTS.md` below its working directory; Codex loads those from
the repo root down to its working directory (runbook: `.codex/README.md`). Crate detail lives in the
crate's `AGENTS.md`: read it before changing that crate, and keep this file lean.

## Priorities

When two valid approaches conflict, decide in this order:

1. **Safety (rules 1, 2, 11):** never panic or abort on a user program, never leak Rust, no `unsafe`.
2. **Honest checks and spec parity:** docs say what the code does, and both engines behave identically.
3. **Clean architecture:** one home per concern, thin codegen.
4. **Readability.**
5. **Implementation effort**, last by a wide margin.

## Do this first: task routing

| If the task involves… | First… |
| --- | --- |
| Changing Rust under `crates/`: a builtin, stdlib member, parser rule, check, codegen arm, helper | Use the **function-index** skill before reading code |
| Where new code belongs | `docs/ARCHITECTURE.md` §0, then the crate map below |
| The language surface: keyword, grammar, operator, type, semantics | Read `docs/SYNTAX.md` + `docs/GRAMMAR.md`; update them in the same change and refresh the **writing-doge** skill if a keyword/stdlib member/CLI behaviour changed |
| Compiler pipeline / crate boundaries | Read `docs/ARCHITECTURE.md`, then the target crate's `AGENTS.md` |
| Error messages / diagnostics | Read `docs/ERRORS.md`: meme framing, precise content |
| Writing a `.doge` program or `examples/*.doge` test | Use the **writing-doge** skill: Python instincts get Doge wrong |
| Adding/removing a crate or folder | Use the **maintaining-agents** skill afterward |
| A guard test fails | Read its message: it names the owner file and the fix |
| Changing a skill | Edit `.agents/skills/<name>`, then mirror it to `.claude/skills/<name>` |

## Hard rules: never break, not even while debugging

1. **No `unsafe`**: not in runtime, generated code, or "temporarily".
2. **The runtime never panics on user-program errors**: every fallible op returns
   `Result<Value, DogeError>` so `pls`/`oh no` can catch it. Panics are for compiler bugs only.
3. **Language-surface changes update `docs/` in the same change** (`SYNTAX`, `GRAMMAR`, `STDLIB`,
   `CLI`, `ERRORS`, `PACKAGING`) and the **writing-doge** skill when a keyword/stdlib member/CLI
   command changes. Never let spec drift.
4. **One source of truth for keywords**: the `KEYWORDS` table in `doge-compiler`, read elsewhere
   through `keyword_names()`. Never a second keyword list.
5. **Generated Rust is thin glue**: behaviour lives in `doge-runtime`; codegen only wires calls. If
   codegen emits logic, it belongs in the runtime.
6. **Every language feature ships an `examples/*.doge`** that runs as an integration test on both
   engines: untested syntax doesn't exist.
7. **Plans are not instructions**: an open issue, a roadmap idea, or a TODO is implemented only when
   asked.
8. **Doge errors always carry real info**: `file:line:column` and a caret under the offending range,
   plus a concrete fix hint wherever one exists; an uncaught runtime error also names its type and
   the calls that led there. Never trade clarity for the joke (`docs/ERRORS.md`).
9. **Compile-time checks stay honest**: a check is fully enforced or not shipped; no warnings that lie.
10. **Minimal dependencies**: lexer and parser are hand-written. A new crate dep needs a stated reason
    (the list: `docs/ARCHITECTURE.md` §3).
11. **Rust never leaks to the user**: no rustc output, Rust type names, or Rust panics anywhere a Doge
    user sees. Generated code compiles by construction; a rustc rejection or a panic from generated code
    is a Doge compiler bug, reported as one, never shown raw. The sharp-edges guarantees
    (`crates/doge-runtime/AGENTS.md`) are tested, not aspirational.
12. **Never fan out to sub-agents unless explicitly asked**: do the work in the main thread.
13. **Releases, tags, version bumps, and pushes are user-initiated only**: never run `git tag`, push to
    `main`, force-push, bump the workspace version, or run any `gh release` write command on your own
    initiative. Propose the exact commands and stop. See Releases.

Enforced by: 1 `unsafe_code = "forbid"`; 2 `panics_are_compiler_bugs`, `no_panic_lints`,
`runtime_messages_match_the_snapshot`; 3 the `docs_contract` guards; 4 `keywords`,
`editor_keywords_match`; 5 `codegen_emitted_control_flow`; 6 `examples_cover_the_language`,
`examples_have_out_or_are_imported`; 8 `runtime_report_matches_diagnostics`; 10 `deps_have_reasons`,
`deps_table`.

## Domain

- **Keywords:** doge-speak statements plus the universal `if`/`for`/`while`/`return` family; the
  complete list is `docs/SYNTAX.md` §1.
- **Pipeline:** lexer (indentation-aware, fuses `oh no`) → recursive-descent parser → AST checks → Rust
  codegen → `rustc`/`cargo` build → cached native binary (location: `docs/CLI.md` "Build cache").

Authoritative spec is `docs/` (`README`, `SYNTAX`, `GRAMMAR`, `STDLIB`, `ERRORS`, `ARCHITECTURE`,
`CLI`, `PACKAGING`). When code and docs disagree, that's a bug: fix the mismatch, don't work around it.

## Crate map: one home per concern

Read only the crate relevant to the task; grep before scanning.

| Path | Owns |
| --- | --- |
| `crates/doge-runtime/` | What the language *means at runtime*: `Value`, operators, builtins, objects, collection methods, stdlib, concurrency, errors |
| `crates/doge-compiler/` | Turning *source into Rust*: keywords, lexer, parser, AST, checks, diagnostics, builtin and module tables, formatter, completion, codegen |
| `crates/doge-interp/` | *Evaluating the checked AST directly*: the tree-walking interpreter behind `doge repl` and `doge test` |
| `crates/doge-lsp/` | The *language server* behind `doge lsp`: thin glue over `doge-compiler` |
| `crates/dogelang/` | The *user's terminal experience*: the `doge` binary, subcommands, build cache |
| `crates/doge-guards/` | *Keeping the rules honest*: guard tests over sources, manifests, workflows (not published) |
| `scripts/` | Dev scripts; `verify.sh` runs what CI runs |
| `tools/` | Pinned dev tools and config: jscpd (CI, `verify.sh`), cargo-about (release workflow) |
| `examples/` | `.doge` programs that double as integration tests (`.out` sibling asserts stdout) |
| `docs/` | Authoritative language spec |
| `editors/`, `brand/` | VS Code integration; logo/brand kit |
| `fuzz/`, `bench/` | Fuzz targets (`scripts/fuzz.sh`, nightly); benchmark programs (`scripts/bench.sh`) |

`check` and `codegen` never depend on each other; what both need lives in `ast`, `builtins`, or
`symbols` (guard `check_codegen_isolated`). A concern never lives in two crates.

## Conventions

- **Rust:** no `unwrap()`/`expect()` outside tests (compiler-internal invariants may use
  `expect("compiler bug: …")`).
- **Naming:** meme words are user-facing (keywords, CLI, errors); internal Rust uses plain names
  (`parse_try_statement`, not `parse_pls`). AST nodes/tokens mirror the keyword they represent.
- **Tests:** unit tests colocated (`#[cfg(test)]`); every feature also gets an `examples/*.doge`.
- **No magic values, no dead code, no half-finished features on main.**
- **Default to zero comments:** names and structure carry meaning. Comment only a genuine *why* the
  next reader would otherwise get wrong. Never: restate the code or the name, narrate history or what
  changed, cite a plan, ticket, or review, add section dividers, or write `Args:`/`Returns:`
  boilerplate.

## Verify: `scripts/verify.sh` (repo root, bash)

It runs what CI runs, in CI's order, on the toolchain `rust-toolchain.toml` pins; `--help` lists the
stages. Iterate with `--fast` (fmt, clippy, guards) or `--skip a,b`; run it in full before any push.
Any failure is a failing build: fix it in the same change (`cargo fmt --all` fixes fmt). `Cargo.lock`
is committed; commit lockfile updates alongside dep changes.
One example on both engines: `cargo test -p dogelang --test examples -- <name>` (`DOGE_BLESS=1`
rewrites its `.out`).

## Definition of done

- `scripts/verify.sh` green; language-surface changes carry their docs, skill update, and example
  (rules 3 and 6).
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
`.github/workflows/release.yml` does the rest, through crates.io and the GitHub
release. Never `gh release create`/`edit` by hand: it bypasses CI and races the
workflow's draft. A transient failure: rerun the failed jobs (published crates are skipped, uploads
overwrite). A failure that needs a code change: fix on a branch, merge to `main` via PR, delete the
draft; then delete the tag and re-tag the new commit **only if no crate of that version reached
crates.io**, otherwise bump the patch version and tag that. Owner setup and runbook:
`CONTRIBUTING.md` § Releasing. Notes: fill `.github/release-notes-template.md` from `CHANGELOG.md` and
hand them to the user; never commit filled-in notes.
