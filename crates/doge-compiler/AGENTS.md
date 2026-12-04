# doge-compiler

**Turning source into Rust.** Lexing, parsing, checking, formatting, and codegen. Behaviour that a Doge
value *means* belongs in `doge-runtime`, not here.

## Layout

- `keywords.rs`: the single keyword table (`KEYWORDS`, read through `keyword_names`). **Never write a
  second keyword list** (root rule 4).
- `token.rs`: `TokenKind`, `Token`, `Span` (byte range plus line/column).
- `lexer/`: `mod` + `scan` + `strings`. Indentation-aware; fuses `oh no` into one token.
- `parser/`: `mod` (`MAX_NESTING`, `parse_repl`) + `stmt` + `compound` + `targets` + `expr` +
  `primary` + `foreign` (other languages' syntax) + `recover` (error recovery).
- `ast/`: `mod` + `ops` + `params` + `dump` + `analysis` (spans, `for_each_child_block`, hoisting) +
  `binding` (`Res`, `FrameLayout`: what the resolver writes into the tree).
- `resolve/`: `mod` + `frame` + `walk` + `lookup`. Binds every name to its slot and lays out every frame:
  the **only** name resolution; check, codegen, and the interpreter read it.
- `symbols.rs`: `ProgramIndex` (per-file `FileTable`, classes, methods, effective `init`) and
  `walk_ancestry`.
- `check/`: `mod` + `stmt` + `scopes` + `unknown` (names), `check/flow/` (`mod` + `scope` + `names`:
  definite assignment), `resolve` + `calls` + `bind` (against the `ProgramIndex`), `lint` (warnings).
  Every user diagnostic is here.
- `session.rs`: `SessionScope`, the REPL top level snippets check against.
- `modules/`: `mod` + `loader` + `diag`. The import loader: stdlib, dependency, sibling, and path
  imports into one `Program`.
- `manifest.rs`: `doge.toml` (`semver.rs`: versions); `project.rs`: the dependency graph (git
  via a caller's closure).
- `stdlib.rs`: the module table `MODULES`, one `member!` line per member. `builtins.rs`: the
  `BuiltinFn` table `BUILTINS`. Both are the single source for check, codegen, and the interpreter.
- `codegen/` (Rust): `mod` + `program` + `names` + `analysis` + `callable` + `stmt` + `control`
  + `assign` + `expr` + `flatten` + `calls` + `dispatch` + `zoom`.
- `fmt/`: the token-stream formatter (`doge fmt`).
- `complete.rs`: LSP completion over the keyword, builtin, module tables and AST scope facts.
- `navigate/`: `mod` (`Navigation`) + `bind` + `declare` + `walk` + `locate` + `outline` + `hover`
  + `docs` (`stdlib_docs.tsv`: guard `hover_docs` writes it).
- `diagnostics/`: `mod` (`Diagnostic`, `Suggestion`), `list` (`Diagnostics`), `codes`, `render`
  (text, colour, JSON), `similar` (did you mean), `explain` (`ERROR_INDEX.md`, built in).

## Rules specific to this crate

- **`check` and `codegen` never depend on each other**; what both need lives in `ast`, `resolve`,
  `builtins`, or `symbols` (guard `check_codegen_isolated`).
- **Each big pass is a directory module:** `mod.rs` holds the driver + shared structs, siblings hold
  impl-method groups (`pub(super)`), `tests.rs` (or a `tests/` directory split by concern) its tests.
- **Checks stay honest** (root rule 9): fully enforced or not shipped.
- **New diagnostics:** `docs/ARCHITECTURE.md` §0 lists the code, index entry, and fixture.
- Codegen emits thin glue only (root rule 5).
