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

When the fix is one unambiguous edit (a misspelt name, another language's spelling such as `&&`
or `print(x)`), the hint is followed by the line as it reads fixed, the new text marked with `~`,
and the JSON carries the edit as a `suggestion` an editor can apply:

```
very foreign. much syntax. (error E0213)

  examples/check.doge:2:11
  2 | if x == 1 && x < 5:
    |           ^^ doge writes && as and

such fix: write and
  2 | if x == 1 and x < 5:
    |           ~~~
```

One run reports every problem it finds, ordered by file (the main script first, then each module
in the order it loads) and then by position; an error in an imported module points into that
module. Syntax and import errors come first: when any file fails to parse or import, those are
all reported and the name and call checks wait until they are fixed, so a broken line never
causes a second, made-up error. Each statement reports at most one error, and a block whose
header is broken is skipped whole. A text report shows the first 20 errors and ends with a note
counting the rest (`doge check --format json` lists every one).

A warning (a `W` code) marks code that runs but is almost certainly a mistake: code after a
`return`/`bork`/`continue`/`bonk` that can never run, an import nothing uses, or a function's
local variable nothing reads (a name starting with `_` is exempt). Warnings print to stderr from
`doge check`, `bark`, `build`, `test`, and the REPL, never change what the program prints, and
never fail a run; `doge check --deny-warnings` makes them fail it.

An uncaught runtime error names the file and line and shows that source line (embedded at compile
time, so there is never a Rust backtrace), then the message. It has no caret, code, or hint; its
kind is what `err.type` reads when it is caught, and the error index explains each kind too:

```
very error. much broken.

  examples/divide.doge:2
    bark a // 0
  cannot // by zero
```

The REPL reports a runtime error in this same frame, then returns to the prompt.
Each entry is a file of its own, `<repl-1>`, `<repl-2>`, …, so the path and line
name the entry the failing line was typed in, which may be an earlier one that
defined the function. A snippet stopped by Ctrl-C reports where it stopped:

```
very interrupt. much stop.

  ctrl-c stopped the snippet at <repl-3>:2
```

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

- Every problem in one run, in file and position order, without a cascade: one error per
  statement, nothing from a block whose header is broken, at most 20 errors shown in text.
- A compile error has its code, `path:line:column`, and a caret under the offending range; a
  runtime error has its file, line, and source line.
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
