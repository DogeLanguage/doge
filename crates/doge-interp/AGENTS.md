# doge-interp

**Evaluating the checked AST directly.** The tree-walking interpreter behind `doge repl`,
`doge test`, and `DOGE_INTERP=1`.

## Layout

- `analyze.rs`: fn ids, templates, classes.
- `names.rs`: a file's globals; reading and writing a name's slot.
- `tables.rs`: file, callable, class tables.
- `exec.rs`: statements and `Flow`.
- `expr.rs`: operators; `literals.rs`: the constant pool.
- `call.rs`: functions, `bind_args`. `objects.rs`: methods, constructors, `super`.
  `classes.rs`: class constants.
- `scoped.rs`: lambdas, comprehensions, call-site spreads.
- `natives.rs`: the compiler's `BUILTINS`/`MODULES` in the runtime's `natives`.
- `session.rs`: REPL snippets (own files, file 0's scope), modules, the checker scope.
- `pack.rs`: `pack.zoom`: the reachable globals; replays the units on the pup's thread.

## Rules specific to this crate

- **Parity is the contract:** any behaviour here must match compiled codegen output. Reuse the compiler
  tables and `doge-runtime` value logic; never fork semantics. Locate a failing operation (`at`)
  wherever codegen emits a site.
- Never panic on a user-program error (root rule 2): surface a catchable `DogeError`.
