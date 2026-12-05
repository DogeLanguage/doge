# Doge Error Message Style

How Doge talks to the user when something goes wrong. The `pls`/`oh no`/`bonk`/
`amaze` language constructs themselves are documented in [SYNTAX.md](SYNTAX.md) §7.

Errors are doge-flavored but always carry real information. A compile error, from `doge check`,
`doge bark`, the REPL, or the language server, reads:

```
very unknown. much name. (error E0301)

  hello.doge:2:17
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
and the JSON carries the edit as a `suggestion` an editor can apply (the language server offers it
as a quick fix):

```
very foreign. much syntax. (error E0213)

  check.doge:2:11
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
local variable nothing reads (a name starting with `_` is exempt), a binding that shadows a
builtin or a built-in class (which it then hides in its scope), or a `bonk` of an object whose
class does not inherit `Error` (it raises a plain `Bonk`). A warning also marks a call
to a deprecated module member, which still runs but will be removed, with the call rewritten in
its replacement form. Warnings print to stderr from
`doge check`, `bark`, `build`, `test`, and the REPL, never change what the program prints, and
never fail a run; `doge check --deny-warnings` makes them fail it.

Every deprecation reads `very old. much deprecated.` and marks a call that still works but goes
away in a future release. A deprecated module member (`W0602`) is caught at compile time, as above.
A deprecated collection method (a `W08xx` code, such as `Dict.remove`) shares its name with a method
another type keeps (`List.remove`), so only the running program knows which one a call reaches: the
program prints the warning to stderr the first time the call runs, with the code, the call under a
caret with what changed, and a `such fix:` line naming the replacement, after anything it already
printed.

An uncaught runtime error reads like a compile error, identical from a built binary and the
interpreter (`doge test` and the REPL). The headline names its kind, the one
`err.type` reads when it is caught and `doge explain` looks up. The location is
`path:line:column` of the expression that failed, in the function it is in, with the message after
the caret. Below it, most recent first, come the calls that led there, each with the line that
made it:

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
the `pack.fetch` that received it. The source lines are embedded at compile time, without their
comments, so there is never a Rust backtrace. Colour works as for compile errors ([CLI.md](CLI.md#diagnostics)). `doge test`
shows a failing test's error in this same shape.

The REPL reports a runtime error in this same shape too, then returns to the prompt. Each entry is
a file of its own, `<repl-1>`, `<repl-2>`, …, so each frame names the entry its line was typed in,
which may be an earlier one that defined the function. A snippet stopped by Ctrl-C reports where
it stopped:

```
very interrupt. much stop.

  ctrl-c stopped the snippet at <repl-3>:2:7
```

A failed `amaze` assertion is one such runtime error: its category is `AssertError`
and its message is the text after the comma (`amaze cond, "much wrong"`) or the
default `such amaze. much false.` when none is given.

Tone: meme in the framing, precision in the content. Never sacrifice clarity for
the joke.

A *caught* error (`pls`/`oh no`) is not just this text: `oh no err!` binds an
`Error` object carrying the same class, message, hint, and raise location the
report above shows, as `err.type`, `err.message`, `err.hint`, `err.file`, and
`err.line`. A user error class (`many DogMissing much Error:`) is reported under
its own name, `very error. much broken. (DogMissing)`, and when its class defines
the display hook `show`, the report's message line is what `show` returns (while
`err.message` stays the text given to `super.init`). The attributes and the
`bonk err` re-raise semantics live in [SYNTAX.md](SYNTAX.md) §7.

Rules:

- Every problem in one run, in file and position order, without a cascade: one error per
  statement, nothing from a block whose header is broken, at most 20 errors shown in text.
- A compile error has its code, `path:line:column`, and a caret under the offending range; a
  runtime error has its kind, the same location and caret, and the calls that led there.
- A concrete fix hint (`such fix: …`) whenever one exists. A runtime error keeps the hint apart
  from its message, so a caught `err.message` states only what went wrong.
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
