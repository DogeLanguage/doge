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
- `ast/`: `mod` + `ops` + `params` + `dump` + `analysis`: spans, `for_each_child_block`, hoisting, and
  capture facts, shared by check, codegen, **and** the interpreter.
- `symbols.rs`: `ProgramIndex` (per-file `FileTable`, classes, methods, effective `init`) and
  `walk_ancestry`.
- `check/`: `mod` + `stmt` + `scopes` + `unknown` (names), `resolve` + `calls` (against the
  `ProgramIndex`), `lint` (warnings), `session`. Every user diagnostic lives here.
- `modules/`: `mod` + `loader` + `diag`. The import loader: stdlib, dependency, sibling, and path
  imports into one `Program`, with cycle detection.
- `manifest.rs` parses and validates `doge.toml` (`semver.rs`: versions, the `doge` requirement);
  `project.rs` resolves the dependency graph (git sources through a caller's closure: no network).
- `stdlib.rs`: the module table `MODULES`, one `member!` line per member. `builtins.rs`: the
  `BuiltinFn` table `BUILTINS`. Both are the single source for check, codegen, and the interpreter.
- `codegen/` (Rust): `mod` + `program` + `names` + `analysis` + `callable` + `stmt` + `assign` +
  `expr` + `flatten` + `calls` + `dispatch` + `zoom`.
- `fmt/`: `mod`, the token-stream formatter (`doge fmt`).
- `complete.rs`: LSP completion over the keyword, builtin, module tables and AST scope facts.
- `navigate/`: `mod` (`Navigation`) + `bind` + `declare` + `walk` + `locate` + `outline` + `hover`
  + `docs` (`stdlib_docs.tsv`: guard `hover_docs` writes it).
- `diagnostics/`: `mod` (`Diagnostic`, `Suggestion`), `list` (`Diagnostics`), `codes`, `render`
  (text, colour, JSON), `similar` (did you mean), `explain` (`ERROR_INDEX.md`, built in).

## Rules specific to this crate

- **`check` and `codegen` never depend on each other**; what both need lives in `ast`, `builtins`, or
  `symbols` (guard `check_codegen_isolated`).
- **Each big pass is a directory module:** `mod.rs` holds the driver + shared structs, siblings hold
  impl-method groups (`pub(super)`), `tests.rs` holds its tests (a `tests/` directory split by
  concern once it outgrows the test-file limit, as in `codegen/tests/`). New passes follow this shape.
- **Checks stay honest** (root rule 9): fully enforced or not shipped.
- **New diagnostics** follow `docs/ERRORS.md`: a new code in `diagnostics/codes.rs`, its
  `ERROR_INDEX.md` entry, a `tests/fixtures` case (`DOGE_BLESS=1` writes its `.expected`).
- Codegen emits thin glue only: if you're writing logic here, it belongs in `doge-runtime` (root rule 5).
