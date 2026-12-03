# doge-interp

**Evaluating the checked AST directly.** The tree-walking interpreter behind `doge repl`. It calls
`doge-runtime` directly and must match compiled output — the examples parity suite asserts it.

## Layout

- `analyze.rs`: program-wide fn ids, closure captures (the compiler's `capture_layout`), and the
  flattened class table.
- `exec.rs`: statements and `Flow`.
- `expr.rs`: operators via a binop map.
- `call.rs`: functions, methods, constructors, `super`, `bind_args` (`Params::bind_plan`).
- `natives.rs`: registers each builtin and stdlib member from the compiler's `BUILTINS`/`MODULES`
  tables, called through the runtime's `natives` registry (not a second copy).
- `session.rs`: REPL snippets (own files, file 0's scope), modules, the checker's scope.
- `pack.rs`: `pack.zoom` replays the units in a fresh interpreter on the pup's thread.

## Rules specific to this crate

- **Parity is the contract:** any behaviour here must match compiled codegen output. Reuse the compiler
  tables and `doge-runtime` value logic — never fork semantics into the interpreter.
- Never panic on a user-program error (root rule 2) — surface a catchable `DogeError`.
