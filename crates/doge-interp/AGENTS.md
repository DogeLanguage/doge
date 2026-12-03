# doge-interp

**Evaluating the checked AST directly.** The tree-walking interpreter behind `doge repl`. It calls
`doge-runtime` directly and must match compiled output (the parity suites assert it).

## Layout

- `analyze.rs`: program-wide fn ids, closure captures (the compiler's `capture_layout`), and the
  flattened class table.
- `exec.rs`: statements and `Flow`.
- `expr.rs`: operators via a binop map.
- `call.rs`: functions, methods, constructors, `super`, and `bind_args` (binds by the compiler's
  `Params::bind_plan`).
- `natives.rs`: registers each builtin and stdlib member from the compiler's `BUILTINS`/`MODULES`
  tables, called through the runtime's `natives` registry.
- `pack.rs`: `pack.zoom` spawns a fresh interpreter over the `Arc<Program>` on the pup's thread; the
  one native that needs engine state.

## Rules specific to this crate

- **Parity is the contract:** any behaviour here must match compiled codegen output. Reuse the compiler
  tables and `doge-runtime` value logic; never fork semantics. Locate a failing operation (`at`)
  wherever codegen emits a site.
- Never panic on a user-program error (root rule 2) — surface a catchable `DogeError`.
