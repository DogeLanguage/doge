# doge-interp

**Evaluating the checked AST directly.** The tree-walking interpreter behind `doge repl`. It calls
`doge-runtime` directly and must match compiled output.

## Layout

- `analyze.rs`: fn ids, function templates with their frame layouts, the flattened class table.
- `names.rs`: reads and writes a name's slot (call frame or globals).
- `exec.rs`: statements and `Flow`.
- `expr.rs`: operators via a binop map; `literals.rs`: the Str and big Int constant pool.
- `call.rs`: functions, methods, constructors, `super`, `bind_args` (`Params::bind_plan`).
- `natives.rs`: registers the compiler's `BUILTINS`/`MODULES` in the runtime's `natives`.
- `session.rs`: REPL snippets (own files, file 0's scope), modules, the checker's scope.
- `pack.rs`: `pack.zoom` replays the units in a fresh interpreter on the pup's thread.

## Rules specific to this crate

- **Parity is the contract:** any behaviour here must match compiled codegen output. Reuse the compiler
  tables and `doge-runtime` value logic; never fork semantics. Locate a failing operation (`at`)
  wherever codegen emits a site.
- Never panic on a user-program error (root rule 2): surface a catchable `DogeError`.
