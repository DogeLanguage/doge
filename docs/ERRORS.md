# Doge Error Message Style

How Doge talks to the user when something goes wrong. The `pls`/`oh no`/`bonk`/
`amaze` language constructs themselves are documented in [SYNTAX.md](SYNTAX.md) §7.

Errors are doge-flavored but always carry real information (file, line, caret):

```
very error. much confuse.

  examples/hello.doge:4
    bark "hello" + 5
                 ^ cannot + a Str and an Int

such fix: turn the Int into a Str first, e.g. str(5)
```

An uncaught runtime error reads the same way, showing the source line it came
from (embedded at compile time, so there is never a Rust backtrace):

```
very error. much broken.

  examples/divide.doge:3
    bark a // 0
  cannot // by zero
```

The REPL reports a runtime error in this same frame, with `<repl>` as the path and
the line within the snippet just entered, then returns to the prompt.

A failed `amaze` assertion is one such runtime error: its category is `AssertError`
and its message is the text after the comma (`amaze cond, "much wrong"`) or the
default `such amaze. much false.` when none is given — printed in the same
file/line/source-line frame.

Tone: meme in the framing, precision in the content. Never sacrifice clarity for
the joke.

A *caught* error (`pls`/`oh no`) is not just this text: `oh no err!` binds a
structured `Error` value carrying the same category, message, and raise location
the report above shows — `err.type` / `err.message` / `err.file` / `err.line`.
The value's fields and `bonk err` re-raise semantics live in
[SYNTAX.md](SYNTAX.md) §7.

Rules:

- One issue at a time, never a wall of errors.
- Always file, line, and caret pointing at the offending spot.
- A concrete fix hint (`such fix: …`) whenever one exists.
- An Int longer than 40 digits in a runtime error message shows its first and last
  ten digits and its digit count, `1000000000…0000000000 (401 digits)`; `bark` and
  `str()` still print it in full.
- Compile errors get friendly memed framing, e.g. a missing `wow` is
  `"very incomplete. such missing wow. (did the script end early?)"` and a tab in
  leading whitespace is `"very tab. much confuse."`.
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

## Import diagnostics

Importing another `.doge` file ([SYNTAX.md](SYNTAX.md) §9) has its own errors,
each pointing at the offending `so` line in the file that wrote it:

- **Unknown module** — `very import. much unknown.` — `so nope` names neither a
  built-in module nor a `nope.doge` next to the importing file. The hint names the
  file to create, or the built-in modules.
- **Loose statement in a module** — `very loose. much module.` — a module file
  only defines things; a statement that would run at import time is rejected with
  a "wrap it in a function, or move it to your main script" hint.
- **Import cycle** — `very loop. much import.` — files that import each other in a
  loop; the message spells out the chain (`a → b → a`).
- **Stdlib shadow** — `very shadow. much confuse.` — a user file named like a
  built-in module (`nerd.doge`) can never be reached; the hint is to rename it.

An uncaught runtime error inside an imported module reports *that module's* file
and line, not the entry script's.

## Function-header and call diagnostics

Parameters with defaults, keyword arguments, and variadics ([SYNTAX.md](SYNTAX.md)
§6) each carry their own diagnostic:

- **Arity out of range** — `very args. much wrong.` — a call supplies too few or
  too many arguments. The message states what the callee accepts: `add2 takes 2
  arguments, got 1` for a fixed header, `greet takes 1 or 2 arguments, got 0` with
  one optional parameter, `pick takes 1 to 3 arguments, got 4` for a wider range,
  or `party takes at least 1 argument, got 0` when a variadic makes the top
  unbounded. The hint echoes the call shape (`greet(name, mood = …, many rest)`).
  A direct call is caught at compile time; a call through a value at run time,
  with the same wording. A method is named by the class that defines it
  (`Pup.greet`), even when a subclass instance calls it.
- **Required after default** — `very order. much default.` — a parameter with no
  default follows one with a default; the hint is to move defaulted parameters to
  the end.
- **Variadic not last** — `very rest. much greedy.` — `many rest` is followed by
  another parameter; it must be the final one.
- **Non-literal default** — `very default. much dynamic.` — a default value is not
  a literal; the hint lists the allowed forms (`0`, `"hi"`, `true`, `none`, `[ ]`).
- **Duplicate parameter** — `very twice. much name.` — a parameter (or the
  variadic) repeats a name in the same header.
- **Keyword ordering** — `very order. much muddle.` — a positional argument follows
  a keyword one.
- **Repeated keyword** — `very keyword. much repeat.` — the same keyword name is
  passed twice at a call, or a keyword names a parameter already filled
  positionally.
- **Unknown keyword** — `very keyword. much unknown.` — a keyword name matches no
  parameter (or names the variadic, which cannot be filled by keyword); the hint
  shows the call shape.
- **Keyword where none is allowed** — `very keyword. much dynamic.` — a keyword
  argument is passed to a method, a stored function value, or a builtin; the hint
  is to pass it positionally or call the function by a name doge knows.

## Object and inheritance diagnostics

Objects (`many`) and single inheritance (`many Child much Parent:`, `super`) carry
their own compile-time diagnostics ([SYNTAX.md](SYNTAX.md) §8):

- **Unknown parent** — `very parent. much unknown.` — a class inherits from a name
  that is not a class defined in the same file (a parent in another file is not
  supported); the hint is to define it here or fix the name.
- **Inheritance cycle** — `very loop. much family.` — a class is its own ancestor;
  the message spells out the chain (`A → B → A`) and the hint is to break it.
- **`super` outside a method** — `very super. much lost.` — `super.method(…)` is
  used somewhere other than a method body (a plain function, a nested closure, or
  the top level).
- **`super` without a parent** — `very super. much orphan.` — `super` is used in a
  method of a class that declares no parent; the hint shows the `much Parent` form.
- **Unknown `super` method** — `very super. much unknown.` — `super.method(…)`
  names a method no ancestor defines; the hint is to check the method name.
- **`super` as a value** — `very super. much confuse.` — `super` is written without
  a `.method(…)` call (a bare `super`, or a `super.field` access); it exists only to
  call a parent method.
