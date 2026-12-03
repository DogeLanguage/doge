# doge-compiler

**Turning source into Rust.** Lexing, parsing, checking, formatting, and codegen. Behaviour that a Doge
value *means* belongs in `doge-runtime`, not here.

## Layout

- `keywords.rs`: the single keyword table (`KEYWORDS`, read through `keyword_names`). It drives lexer
  lookup and diagnostic spellings. **Never write a second keyword list** (root rule 4).
- `token.rs`: `TokenKind`, `Token`, and `Span`.
- `lexer/`: `mod` + `scan` + `strings`. Indentation-aware; fuses `oh no` into one token.
- `parser/`: `mod` + `stmt` + `targets` (binding targets, parameters) + `expr` (binary levels from
  `LOGIC_LEVELS`/`ARITH_LEVELS`); `parse_repl` for snippets. Hand-written recursive descent.
- `ast/`: `mod` + `params` + `dump` + `analysis`. `Stmt::span`/`Expr::span`, `for_each_child_block`,
  hoisting, and `free_names`/`capture_layout`/`FuncDefRef` facts, shared by check, codegen, **and**
  the interpreter.
- `symbols.rs`: `ProgramIndex` (per-file `FileTable`, every class with its parent, methods, and
  effective `init`), built once per `Program`, and `walk_ancestry`, which the interpreter reuses.
- `check/`: `mod` + `stmt` + `scopes` (names), `resolve` + `calls` (uses and calls against the
  `ProgramIndex`), `headlines`, `session` (`SessionScope`). Every user diagnostic lives here
  (docs/ARCHITECTURE.md §0).
- `modules/`: `mod` + `diag`. The import loader: stdlib, dependency, sibling, and string-path
  imports into one `Program`, with cycle detection.
- `manifest.rs` parses and validates `doge.toml` (`semver.rs`: versions and the `doge` requirement);
  `project.rs` resolves the dependency graph (git sources through a caller's closure: no network).
- `stdlib.rs`: the module table `MODULES`, one `member!` line per member. `builtins.rs`: the
  `BuiltinFn` table `BUILTINS`. Both are the single source for check, codegen, and the interpreter.
- `codegen/`: `mod` + `program` + `names` + `analysis` + `callable` + `stmt` + `assign` + `expr` +
  `calls` + `dispatch`. Rust codegen.
- `fmt/`: `mod`, the token-stream formatter behind `doge fmt`.
- `complete.rs`: LSP completion from the keyword, builtin, and module tables and AST scopes.
- `diagnostics.rs`: `Diagnostic`, `arity_phrase`, `source_line`, `split_source_lines`.

## Rules specific to this crate

- **`check` and `codegen` never depend on each other**; what both need lives in `ast`, `builtins`, or
  `symbols` (guard `check_codegen_isolated`).
- **Each big pass is a directory module:** `mod.rs` holds the driver + shared structs, siblings hold
  impl-method groups (`pub(super)`), `tests.rs` holds its tests (a `tests/` directory split by
  concern once it outgrows the test-file limit, as in `codegen/tests/`). New passes follow this shape.
- **Checks stay honest** (root rule 9): fully enforced or not shipped.
- **New diagnostics** follow `docs/ERRORS.md`: meme framing, file/line/caret, concrete fix hint.
- A keyword, grammar rule, or CLI behaviour change updates `docs/` and the **writing-doge** skill in the
  same change (root rule 3).
- Codegen emits thin glue only: if you're writing logic here, it belongs in `doge-runtime` (root rule 5).
