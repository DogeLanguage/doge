# Doge Error Message Style

How Doge talks to the user when something goes wrong. The `pls`/`oh no`/`bonk`/
`amaze` language constructs themselves are documented in [SYNTAX.md](SYNTAX.md) §7.

Errors are doge-flavored but always carry real information. A compile error, from `doge check`,
`doge bark`, the REPL, or the language server, reads:

```
very unknown. much name. (error E0301)

  examples/hello.doge:2:17
  2 | bark "hello " + nmae
    |                 ^^^^ doge does not know the name nmae

such fix: declare it first: such nmae = …
```

The headline names the severity (`error` or `warning`) and a stable code; `doge explain E0301`
prints the code's entry in the [error index](../crates/doge-compiler/ERROR_INDEX.md): its cause, a
minimal example, and the fix. The location is `path:line:column`, and the caret underlines the
whole offending range, lined up under wide characters. A secondary label points at a related spot
with `-` underlines, such as `first defined here` on a duplicate definition. `doge check --format
json` gives the same as JSON ([CLI.md](CLI.md#diagnostics)).

An uncaught runtime error reads the same way, identical from a built binary and the interpreter
(`doge test`, the REPL, `DOGE_INTERP=1`). The headline names its kind, the one `err.type` reads
when it is caught and `doge explain` looks up. The location is `path:line:column` of the
expression that failed, in the function it is in, with the message after the caret. Below it, most
recent first, come the calls that led there, each with the line that made it:

```
very error. much broken. (DivisionByZero)

  feed.doge:2:12 in share
  2 |     return treats // pups
    |            ^^^^^^^^^^^^^^ cannot // by zero

  from feed.doge:7:14 in feed_all
  7 |         bark share(12, n)
    |              ------------
  from feed.doge:10:1
  10 | feed_all([3, 0])
     | ----------------
```

The error comes first, as in a compile error, so both read top-down from what went wrong; the
stack below it gives the context. A call repeated in a row (recursion) shows once, then
`[the call above repeated 998 more times]`; a stack with more than 13 distinct calls shows the 10
innermost and the 3 outermost, with `[... N more calls ...]` between. A `such fix:` hint ends the
report when the error has one:

```
very error. much broken. (RecursionLimit)

  countdown.doge:2:12 in countdown
  2 |     return countdown(n - 1)
    |            ^^^^^^^^^^^^^^^^ too much recursion: more than 1000 calls deep

  from countdown.doge:2:12 in countdown
  2 |     return countdown(n - 1)
    |            ----------------
  [the call above repeated 998 more times]
  from countdown.doge:5:1
  5 | countdown(3)
    | ------------

such fix: make sure every recursive call moves toward a case that returns without recursing, or use a loop
```

`bonk err` re-raises with the original stack, so the report shows where the error began, then the
`bonk`, then the calls above it. An error from a pup (`pack.zoom`) shows the pup's own calls, then
the `pack.fetch` that received it. The source lines are embedded at compile time, so there is never
a Rust backtrace. Colour works as for compile errors ([CLI.md](CLI.md#diagnostics)). The REPL
reports a runtime error in this same shape, with `<repl>` as the path, then returns to the prompt;
`doge test` names a failing test's error and its `path:line:column` on one line.

A failed `amaze` assertion is one such runtime error: its category is `AssertError`
and its message is the text after the comma (`amaze cond, "much wrong"`) or the
default `such amaze. much false.` when none is given.

Tone: meme in the framing, precision in the content. Never sacrifice clarity for
the joke.

A *caught* error (`pls`/`oh no`) is not just this text: `oh no err!` binds a
structured `Error` value carrying the same category, message, and raise location
the report above shows — `err.type` / `err.message` / `err.file` / `err.line`.
The value's fields and `bonk err` re-raise semantics live in
[SYNTAX.md](SYNTAX.md) §7.

Rules:

- One issue at a time, never a wall of errors.
- A compile error has its code, `path:line:column`, and a caret under the offending range; a
  runtime error has its kind, the same location and caret, and the calls that led there.
- A concrete fix hint (`such fix: …`) whenever one exists.
- A new diagnostic kind gets a new code and an error index entry; a code is never reused.
- An Int longer than 40 digits in a runtime error message shows its first and last
  ten digits and its digit count, `1000000000…0000000000 (401 digits)`; `bark` and
  `str()` still print it in full.
- Compile errors get friendly memed framing, e.g. a missing `wow` is
  `very incomplete. such missing wow.` and a tab in leading whitespace is
  `very tab. much confuse.`.
- Rust never leaks: the user must never see rustc
  output, Rust type names, or a Rust panic. If `rustc` rejects generated code, or
  `doge` or a program it built panics, that is a Doge compiler bug and is reported
  as one, never as raw Rust errors. A panic prints this report and exits with
  status 101:

  ```text
  very bug. much sorry.

    doge crashed. this is a doge bug, not your script.
    pls report it at https://github.com/DogeLanguage/doge/issues with this log:

      doge <version> (<platform>)
      <the internal panic message and where it happened>
  ```

  The first log line names the doge version and the platform it was built for,
  as CPU, OS, and C library (`x86_64-linux-gnu`, `aarch64-macos`), so the report
  pins down the build that crashed.

  A rustc rejection carries the same headline with `the Rust that doge generated
  failed to build. this is a doge bug, not your script.` and the path of the
  captured `build.log` to attach.

## Toolchain errors

A missing or outdated Rust toolchain is a setup problem, never reported as a doge
bug, and so is a build that fails for any reason other than rustc rejecting the
generated Rust (no linker, no network, a full disk, a missing `--target`): each
gets its own headline and fix ([CLI.md](CLI.md#toolchain-handling)). Without `cargo`, `doge` prints `very rust. much missing.` with a link to
rustup. A `rustc` older than the workspace `rust-version` stops before the build
(exit status 1) and names both versions:

```text
very rust. much old.

  doge builds scripts with Rust 1.86 or newer, but found Rust 1.80.0.

such fix: update Rust with `rustup update stable`
```

## The catalog

The [error index](../crates/doge-compiler/ERROR_INDEX.md) owns the list: every compile code with
its headline, cause, a minimal example, and the fix, then every runtime error kind. Rules that span
several entries:

- An arity message states what the callee accepts: `add2 takes 2 arguments, got 1` for a fixed
  header, `greet takes 1 or 2 arguments, got 0` with one optional parameter, `pick takes 1 to 3
  arguments, got 4` for a wider range, or `party takes at least 1 argument, got 0` with a variadic.
  The hint echoes the call shape (`greet(name, mood = …, many rest)`). A direct call is checked at
  compile time; a call through a value fails at run time with the same wording. A method is named
  by the class that defines it (`Pup.greet`), even when a subclass instance calls it.
- An import diagnostic points at the offending `so` line in the file that wrote it, and an uncaught
  runtime error inside an imported module reports that module's file and line.
