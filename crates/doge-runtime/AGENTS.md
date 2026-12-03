# doge-runtime

**What the language means at runtime.** Anything about the behaviour of a Doge value belongs here, not
in codegen. Generated Rust is thin glue over this crate (root rule 5).

## Layout

- `value/`: `mod` (`Value`) + `int` (`Int`: an `i64` or a `BigInt`) + `int_text` (Int text,
  sub-quadratic) + `str` (`Str`, with its character count) + `shared` (List/Dict/object cells, freed
  without recursion). `ordered_map.rs`: Dict's hash-indexed, insertion-ordered map.
- `display.rs`: how every value prints; `stdout.rs`: the buffered stdout `bark`/`gib` share.
- `ops/`: `mod` + `arith` + `int` + `decimal` + `bits` + `compare` (equality, `in`, order) + `index`
  (indexing, slicing, `iter_value`, unpacking) + `float` (Int meets Float) + `size` (the 32 MiB
  per-number limit, checked before computing).
- `builtins.rs`: the runtime side of every builtin, plus `bark` and string interpolation.
- `functions.rs`: closure cells, `bind_positional`, and `Dispatch`, which routes compiled method
  calls and calls through a value.
- `objects.rs`: object fields, bound-method binding, and method-call errors.
- `args.rs`: the one way to read arguments: `needs` (the `{label} needs {expected}, got {value}` type
  error), typed readers (`str_arg`, `int_arg`, `number_arg`, …), and `take`/`take_opt` for a
  method's exact argument count. Never re-parse an argument or hand-write its type error.
- `methods/`: `mod` (dispatch and `METHOD_TABLES`) + `list` + `dict` + `bytes` + `str` + `sort`
  (`List.sort`).
- `codec.rs`: hand-written base64 and hex for the Bytes and Str methods.
- `stdlib/`: `mod` + one `stdlib/<module>.rs` per [stdlib module](../../docs/STDLIB.md#modules), each
  member a `{module}_{member}` function, + `serialize` (helpers shared by the JSON and DSON codecs).
  Two modules are directories: `stdlib/howl/` (`mod` raw TCP, `http` the HTTP(S) client, `tests`) and
  `stdlib/dson/` (`mod` the API and emitter, `parse` the lexer and parser, `tests`).
- `natives.rs`: the builtin and stdlib wrapper registry and `call_native`, which both engines use.
- `pack.rs`: the concurrency boundary: a `Send` `Packed` mirror that values deep-copy through.
- `error.rs`: `DogeError`/`ErrorKind`, the `Error` value's fields, the recursion guard, and
  `finish_run` (the uncaught-error report).
- `bug.rs`: `report_panics_as_bugs`, the panic hook every `main` installs first.

## Rules specific to this crate

- **Never panic on a user-program error** (root rule 2). Every fallible op returns
  `Result<Value, DogeError>`. `unwrap()`/`expect()` only in tests.
- New `Value` variant → let the exhaustive matches in `ops/` guide you to every site that must handle it.
- A behaviour both engines need lives here: it is the lowest crate both reach.

## Sharp-edges guarantees (tested, root rule 11)

The user never meets Rust's rough edges. Each row has integration tests:

| Rust pain | Doge instead |
| --- | --- |
| Borrow checker, moves, lifetimes | Don't exist for the user: `Rc`/`RefCell`; assigning/passing never invalidates |
| `String` vs `&str`, byte slicing mid-UTF-8 | One `Str`; indexing and `len()` are character-based — `"héllo"[1]` is `"é"` |
| Integer division truncates | `/` always returns Float; `//` is explicit integer division |
| Mixed-type math needs casts | Int, Float, Decimal auto-promote (Int↔Decimal exact; Int↔Float exact or `Overflow`, never inf; Float↔Decimal a `TypeError`) |
| `f64` inf, NaN | Kept (IEEE 754); NaN equals nothing, orders false, sorts last; `/` by 0.0 is `DivisionByZero` |
| Overflow panics/wraps | `Int` is arbitrary precision; past 32 MiB per Int or Decimal, a catchable `Overflow` before computing. A spot needing a machine int (index, `range` bound) raises, never wraps |
| Stack overflow on deep or self-containing values | Printing marks a cycle `[...]`/`{...}`; `==`, `in`, and sorting past 1000 levels raise a catchable `RecursionLimit`; freeing never recurses |
| `unwrap()`/`Option`/`Result` ceremony | `none` is an ordinary value; every runtime error is catchable |
| Out-of-bounds indexing kills the program | Catchable runtime error with file/line/caret |
| `.clone()`, `&`, `*`, `let mut` | Invisible — `such x = y` and calls just work |
| Semicolons, expr-vs-stmt rules | Newlines end statements; no semicolons |

A panic or `rustc` rejection from generated code is a compiler bug, reported as one
([ERRORS.md](../../docs/ERRORS.md)), never as raw Rust.
