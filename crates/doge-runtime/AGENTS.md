# doge-runtime

**What the language means at runtime.** Anything about the behaviour of a Doge value belongs here, not
in codegen. Generated Rust is thin glue over this crate (root rule 5).

## Layout

- `value.rs`: the `Value` enum, its constructors and type names; `ordered_map.rs`: the
  insertion-ordered map behind Dict; `display.rs`: how every value prints.
- `ops/`: `mod` + `arith` + `bits` + `compare` + `index` (indexing, slicing, `iter_value`, unpacking)
  + `float` (Int meets Float: exact rounding, or `Overflow`) + `size` (the 32 MiB per-number limit,
  checked before computing).
- `builtins.rs`: the runtime side of every builtin, plus `bark` and string interpolation.
- `functions.rs`: closure cells, callee resolution, `bind_positional`, the indirect-call arity
  error, and `Dispatch`, which routes compiled method calls and calls through a value.
- `objects.rs`: object fields, bound-method binding, and method-call errors.
- `args.rs`: the one way to read arguments: `needs` (the `{label} needs {expected}, got {value}` type
  error), typed readers (`str_arg`, `bytes_arg`, `int_arg`, `index_arg`, `number_arg`, `seconds_arg`,
  `byte_count`), and `take`/`take_opt` for a method's exact argument count. Builtins, stdlib members,
  and collection methods all use these; never re-parse an argument or hand-write its type error.
- `methods/`: `mod` (dispatch and `METHOD_TABLES`) + `list` + `dict` + `bytes` + `str` + `sort`
  (`List.sort`).
- `codec.rs`: hand-written base64 and hex for the Bytes and Str methods.
- `stdlib/`: `mod` (plus the OS-error wording every module shares) + one `stdlib/<module>.rs` per [stdlib module](../../docs/STDLIB.md#modules), each
  member a `{module}_{member}` function, + `serialize` (helpers shared by the JSON and DSON codecs).
  Two modules are directories: `stdlib/howl/` (`mod` raw TCP, `http` the HTTP(S) client, `tests`) and
  `stdlib/dson/` (`mod` the API and emitter, `parse` the lexer and parser, `tests`).
- `natives.rs`: the registry of builtin and stdlib wrappers, and `call_native`, the one arity check
  plus call both engines use for them.
- `pack.rs`: the concurrency boundary: a `Send`-able `Packed` mirror + `pack_value`/`unpack_packed`
  deep-copy + `spawn_pup`, so pups cross threads without sharing `Rc`.
- `error.rs`: `DogeError`/`ErrorKind`, the `Error` value's fields, `bonk`/`amaze` errors, the
  recursion guard, and `finish_run` (the uncaught-error report).
- `bug.rs`: `report_panics_as_bugs`, the panic hook every generated `main` and the `doge` binary
  install first.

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
| Overflow panics/wraps | `Int` is arbitrary precision. Past 32 MiB per Int or Decimal (`ops/size.rs`), a catchable `Overflow` is raised before computing. Spots needing a machine int (index, `range` bound) raise a catchable error, never wrap |
| `unwrap()`/`Option`/`Result` ceremony | `none` is an ordinary value; every runtime error is catchable |
| Out-of-bounds indexing kills the program | Catchable runtime error with file/line/caret |
| `.clone()`, `&`, `*`, `let mut` | Invisible — `such x = y` and calls just work |
| Semicolons, expr-vs-stmt rules | Newlines end statements; no semicolons |

If generated code ever panics or `rustc` rejects it, that's a compiler bug reported as one
(`very bug. much sorry.`; exact text in `docs/ERRORS.md`), never raw Rust.
