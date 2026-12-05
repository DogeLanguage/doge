# doge-runtime

**What the language means at runtime.** The behaviour of a Doge value belongs here, not in codegen.
Generated Rust is thin glue over this crate (root rule 5).

## Layout

- `value/`: `mod` (`Value`) + `int` (`i64` or `BigInt`) + `int_text` + `str` (`Str`, with its
  character count) + `key` (Dict keys, Set elements) + `range` + `shared` (cells freed without
  recursion).
  `ordered_map.rs`: Dict/Set insertion-ordered map.
- `display.rs`: printing. `hooks.rs`: show, equals. `format.rs`: specs.
  `stdout.rs`, `stdin.rs`: stdio.
- `ops/`: `mod` + `arith` + `int` + `decimal` + `bits` + `sets` + `compare`
  (equality, `in`, order) + `index` (indexing, slicing, iteration, unpacking) + `float` (Int
  meets Float) + `size` (the per-number limit).
- `builtins.rs`: builtins, `bark`, interpolation; `sequences.rs` those over iterables.
- `functions.rs`: closure cells, `bind_args`, `spread_into`, `Dispatch`, `Engine`. `bind.rs`:
  `CallArgs`, `Signature` (binding a call through a value).
  `gather.rs`: comprehension results. `objects.rs`: fields, bound methods, method errors.
- `args.rs`: reading arguments: `needs` (the wrong-argument error), typed readers, `take`/`take_opts`
- `methods/`: `mod` (dispatch, `METHOD_TABLES`) + `list` + `dict` + `set` + `bytes` + `str` + `sort`.
- `codec.rs`: base64, hex.
- `stdlib/`: `mod` + one `stdlib/<module>.rs` per [stdlib module](../../docs/STDLIB.md#modules),
  + `serialize` (JSON, DSON share it). Directories: `stdlib/howl/` (`mod` raw TCP, `wait` its
  sliced blocking calls, `http` HTTP(S) and `redirect` (`http` feature), `proxy`, `no_http` its
  stand-in, `tests/{mod,http}`) and `stdlib/dson/` (`mod` API, emitter; `parse`, `tests`).
- `natives.rs`: builtin and stdlib wrappers; `call_native` binds their arguments.
  `pack.rs`: the concurrency boundary: a `Send` `Packed` mirror, deep copies. `zoom.rs`:
  what a pup can reach.
- `error.rs`: `DogeError`/`ErrorKind`, `Frame` stack (`AtSite`), recursion guard,
  `os_problem`. `error_object.rs`: `Error` objects, `bonk`, `oh no`.
  `report.rs`: the uncaught-error report (`finish_run`, `SourceMap`), deprecation warnings.
  `color.rs`: the colour rule. `interrupt.rs`: the Ctrl-C check of loops and blocking waits.
- `bug.rs`: `report_panics_as_bugs`, the panic hook. `entry.rs`: `run_main` (a generated `main`:
  hook, arguments, big stack) and `on_big_stack`, shared with `doge`.

## Rules specific to this crate

- **Never panic on a user-program error** (root rule 2): return `DogeResult`. Clippy enforces it
  outside tests (`lib.rs`, guard `no_panic_lints`); only a true invariant takes `#[expect]`.
- New `Value` variant → the exhaustive matches in `ops/` lead to every site.
- What both engines need lives here: the lowest crate both reach.

## Sharp-edges guarantees (tested, root rule 11)

The user never meets Rust's rough edges; each row is tested:

| Rust pain | Doge instead |
| --- | --- |
| Borrow checker, moves, lifetimes | Don't exist: `Rc`/`RefCell`; assigning/passing never invalidates |
| `String` vs `&str`, byte slicing mid-UTF-8 | One `Str`; indexing and `len()` are character-based: `"héllo"[1]` is `"é"` |
| Integer division truncates | `/` always returns Float; `//` is explicit integer division |
| Mixed-type math needs casts | Int, Float, Decimal auto-promote (Int↔Decimal exact; Int↔Float exact or `Overflow`, never inf; Float↔Decimal a `TypeError`) |
| `f64` inf, NaN | Kept (IEEE 754); NaN equals nothing, orders false, sorts last; `/` by 0.0 is `DivisionByZero` |
| Overflow panics/wraps | `Int` is arbitrary precision; past the size limit (SYNTAX §3), a catchable `Overflow` before computing. A spot needing a machine int (index, `range` bound) raises, never wraps |
| Stack overflow on deep or self-containing values | Printing marks a cycle `[...]`/`{...}`; `==`, `in`, and sorting past 1000 levels raise a catchable `RecursionLimit`; freeing never recurses |
| `unwrap()`/`Option`/`Result` ceremony | `none` is an ordinary value; every runtime error is catchable |
| Out-of-bounds indexing kills the program | Catchable; uncaught, its type, `file:line:column`, caret, and calls |
| `.clone()`, `&`, `*`, `let mut` | Invisible: `such x = y` and calls just work |
| Semicolons, expr-vs-stmt rules | Newlines end statements; no semicolons |

A panic or `rustc` rejection from generated code is a compiler bug, reported as one
([ERRORS.md](../../docs/ERRORS.md)), never as raw Rust.
