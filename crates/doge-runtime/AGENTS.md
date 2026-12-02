# doge-runtime

**What the language means at runtime.** Anything about the behaviour of a Doge value belongs here, not
in codegen. Generated Rust is thin glue over this crate (root rule 5).

## Layout

- `value.rs` / `ordered_map.rs` — the `Value` enum (incl. objects, insertion-ordered dicts, opaque
  `Socket`/`Pup`/`Bowl` handles).
- `ops/` — operators split by concern (arith + bits + compare + index), plus `size.rs`, the
  32 MiB per-number limit every Int/Decimal result is checked against before it is computed. Matches over `Value` are exhaustive on
  purpose: a new variant is compiler-forced to handle every op.
- builtins — `bark`, `len`, `str`/`int`/`float`, `range`, `iter_value`.
- `objects.rs` — object fields + method dispatch.
- `args.rs` — the one way to read arguments: `needs` (the `{label} needs {expected}, got {value}` type
  error), typed readers (`str_arg`, `bytes_arg`, `int_arg`, `index_arg`, `number_arg`, `seconds_arg`,
  `byte_count`), and `take`/`take_opt` for a method's exact argument count. Builtins, stdlib members, and
  collection methods all use these; never re-parse an argument or hand-write its type error.
- `methods/` — collection methods (`mod` + `list` + `dict` + `bytes` + `str`, `sort` for `List.sort`).
- stdlib — `nerd`/`strings`/`fetch`/`env`/`howl`/`pack`/`json`/`dson`/`nap`. `serialize.rs` holds the
  shared JSON+DSON emit helpers; `nap.rs` holds clock/sleep/date. `howl/` is a directory module:
  `mod.rs` raw TCP sockets, `http.rs` the HTTP(S) client, `tests.rs` both. `dson/` likewise: `mod.rs`
  the public API and emitter, `parse.rs` the lexer and parser, `tests.rs`.
- `pack.rs` — the concurrency boundary: a `Send`-able `Packed` mirror + `pack_value`/`unpack_packed`
  deep-copy + `spawn_pup`, so pups cross threads without sharing `Rc`.
- error model — `bonk` + recursion guard.
- `bug.rs` — `report_panics_as_bugs`, the panic hook every generated `main` and the `doge` binary
  install first, so a panic prints a doge bug report instead of a raw Rust panic.

## Rules specific to this crate

- **Never panic on a user-program error** (root rule 2). Every fallible op returns
  `Result<Value, DogeError>`. `unwrap()`/`expect()` only in tests.
- New `Value` variant → let the exhaustive matches in `ops/` guide you to every site that must handle it.
- A behaviour needed by both check/codegen and the interpreter still lives here — it's the lowest crate
  both reach.

## Sharp-edges guarantees (tested, not aspirational — root rule 11)

The user must never meet Rust's rough edges. Each row has integration tests:

| Rust pain | Doge instead |
| --- | --- |
| Borrow checker, moves, lifetimes | Don't exist for the user — `Rc`/`RefCell`; assigning/passing never invalidates anything |
| `String` vs `&str`, byte slicing mid-UTF-8 | One `Str`; indexing and `len()` are character-based — `"héllo"[1]` is `"é"` |
| Integer division truncates | `/` always returns Float; `//` is explicit integer division |
| Mixed-type math needs casts | Int, Float, exact Decimal mix with auto-promotion (Int↔Decimal exact; Float↔Decimal is a catchable `TypeError`) |
| Overflow panics/wraps | `Int` is arbitrary precision and never overflows silently. Past 32 MiB per Int or Decimal (`ops/size.rs`), a catchable `Overflow` is raised before computing. Spots needing a machine int (index, `range` bound) raise a catchable error, never wrap |
| `unwrap()`/`Option`/`Result` ceremony | `none` is an ordinary value; every runtime error is catchable — no unwrap to forget |
| Out-of-bounds indexing kills the program | Catchable runtime error with file/line/caret |
| `.clone()`, `&`, `*`, `let mut` | Invisible — `such x = y` and calls just work |
| Semicolons, expr-vs-stmt rules | Newlines end statements; no semicolons |

If generated code ever panics or `rustc` rejects it, that's a compiler bug reported as one
(`very bug. much sorry.` + issue URL + internal log; `bug.rs` holds the panic hook, exact text in
`docs/ERRORS.md`) — never raw Rust.
