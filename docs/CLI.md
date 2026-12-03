# Doge CLI

The `doge` binary and its build cache. Internals of the compile pipeline it drives:
[ARCHITECTURE.md](ARCHITECTURE.md).

## Commands

| Command | Effect |
|---|---|
| `doge new <name>` | scaffold a new project directory (`doge.toml`, `main.doge`, `.gitignore`) |
| `doge bark [--locked] [script.doge] [args…]` | compile (cached) and run, forwarding `args…` to the script (`env.args()`); exits with the script's own code. With no path, runs the current project's entry. Options go before the path |
| `doge build [--locked] [-o <path>] [--target <triple>] [script.doge]` | compile (cached) and write the binary to `./<name>` (the package name, or the script stem; `.exe` for Windows), to `<path>`, or into `<path>` when it is a directory. `--target` builds for an installed Rust target (`rustup target add <triple>`) |
| `doge check [--locked] [--format json] [script.doge]` | parse + checks only, no build: reports the first compile error a build would; prints the parsed AST when the script is clean. With `--format json`, prints each diagnostic as a JSON line on stdout instead ([Diagnostics](#diagnostics)) |
| `doge fmt script.doge` | format the file in place to canonical style; `--check` reports without writing |
| `doge test [--locked] <file.doge>` \| `doge test <dir>` | discover and run test functions, reporting aggregate pass/fail |
| `doge update [alias]` | resolve the project's git dependencies again (all, or the one named `alias`) and rewrite `doge.lock` |
| `doge cache clean` \| `doge cache dir` | empty the build cache, or print where it is |
| `doge explain <code>` | print the [error index](../crates/doge-compiler/ERROR_INDEX.md) entry for a diagnostic code (`E0301`) or a runtime error kind (`ValueError`) |
| `doge lsp` | start the language server (LSP over stdin/stdout) for editors: diagnostics, completion, hover, go to definition, references, rename, outline, formatting |
| `doge repl` (or bare `doge`) | start the interactive interpreter — evaluate Doge without a build |

## Diagnostics

A compile error prints in the [ERRORS.md](ERRORS.md) shape, and the command exits 1. Colour marks
the headline, underlines, and hint when stderr is a terminal; a non-empty `NO_COLOR` turns it off,
else `CLICOLOR_FORCE` other than `0` turns it on.

`doge check --format json` (or `--format=json`) writes each diagnostic to stdout as one JSON line,
nothing for a clean script:

```json
{"code":"E0301","severity":"error","headline":"very unknown. much name.","message":"doge does not know the name x","hint":null,"file":"a.doge","range":{"start":{"line":1,"column":6,"offset":5},"end":{"line":1,"column":7,"offset":6}},"labels":[]}
```

`severity` is `error` or `warning`. Lines and columns are 1-based (columns count characters),
`offset` is in bytes, `end` is just past the range, and each label has a `message` and `range`.
`range` is `null` for a whole-file problem. A `doge.toml` problem found while locating the project
still prints as text.

## Script arguments and input

Anything after the script path in `doge bark script.doge alpha beta` is passed
through to the program and read back with `env.args()` (here `["alpha", "beta"]`);
a standalone `doge build` binary takes its arguments straight from the OS in the
same way. An argument that is not valid UTF-8 arrives with each bad byte sequence
replaced by U+FFFD, on both engines. A script killed by a signal makes `doge bark`
exit with 128 + the signal; a crash signal (SIGSEGV, SIGABRT, …) is reported as a
doge bug. A script reads a line of user input with the `gib` builtin, and touches
files or the environment through the `fetch` and `env` modules
([STDLIB.md](STDLIB.md)). In the REPL, `env.args()` is empty.

What a program prints with `bark` goes out a line at a time when stdout is a terminal
and in blocks otherwise (a file or a pipe), and is all written before `gib` reads,
before an uncaught error is reported, and when the program ends. When the reader of
its output goes away (`doge bark x.doge | head -1`), the program stops quietly with
exit status 141, as a shell reports a program stopped by `SIGPIPE`.

## Projects and dependencies

`doge new <name>` scaffolds a project — a directory with a `doge.toml` manifest, a
runnable `main.doge`, and a `.gitignore`. The `<name>` is a single path segment of
letters, digits, `-`, and `_` (so it names one new directory here, never a nested or
parent path). Inside a project, `doge bark`/`build`/
`check` run without a script path (using `[package].entry`) and `doge build` names
the binary after the package. A project declares dependencies (local `path` or
`git`) that `so <alias>` then imports. `--locked` (on `bark`, `build`, `check`,
`test`) turns any change `doge.lock` would need into an error, for CI. The full
story (manifest format, dependency sources, the `doge.lock` lockfile, install and
sharing) is in [PACKAGING.md](PACKAGING.md).

## REPL

`doge repl`, or running `doge` with no arguments, starts an interactive session.
Unlike `bark`/`build`, it never invokes `rustc`: each line is parsed, checked, and
evaluated by the tree-walking interpreter ([ARCHITECTURE.md](ARCHITECTURE.md)), so
results appear instantly. The interpreter runs the same `doge-runtime` a compiled
program does, so behaviour is identical — every `examples/*.doge` produces the same
output through both engines (an enforced test).

- **Prompts.** `doge> ` for a new statement, `...   ` while a construct is still
  open. A bare expression is echoed: `1 + 2` prints `3`; a statement like `bark x`
  or `such x = …` prints only what it would in a script.
- **Multi-line input.** A construct that is not finished on one line — a `such …:`
  function or `many …:` object (closed by `wow`), or an `if`/`for`/`while`/`pls`
  block — keeps reading until a **blank line** runs it, Python-style.
- **Session state.** Bindings persist across lines; a later line may use or redefine
  an earlier one (`such` variables, functions, and objects can be redefined, but a
  `so` constant still cannot be reassigned). `so nerd`/`so strings` make the stdlib
  available. Importing your own `.doge` modules (by name or string path) is not
  supported in the REPL; run the file with `doge bark` to use them.
- **Checked like a build.** A line is checked against everything the session
  defined so far, so a call to an earlier function, object, or module gets the
  same arity and keyword-argument errors a build reports.
- **Errors don't end the session.** A syntax, check, or runtime error is reported in
  the usual doge-flavored form ([ERRORS.md](ERRORS.md)) and the prompt returns with
  state intact.
- **Leaving.** Type `wow` on its own line, or press Ctrl-D (EOF).

## Formatting

`doge fmt script.doge` rewrites the file in canonical style; it prints
`such format: <path>` when it changes something and stays silent when the file was
already formatted. `doge fmt --check script.doge` never writes — it exits `0` if the
file is already formatted and non-zero (with a doge-flavored message) if it is not,
for use in CI.

The formatter works on the token stream, not the AST, so it preserves every `#`
comment (own-line and trailing). It only normalizes whitespace — it never adds or
removes line breaks:

- **Indentation** is four spaces per block.
- **Spacing** is normalized: one space around binary operators, `=`, and augmented
  assignments; a space after `,` and after a dict `:`; tight member access (`a.b`),
  call/index parentheses (`f(x)`, `xs[0]`), unary operators (`-1`, `~x`), and slice
  colons (`xs[1:3]`).
- **Blank lines** are capped at one in a row, with leading and trailing blanks
  trimmed and the file ending in a single newline.
- A bracketed expression the author split across lines keeps its line breaks (only
  re-indented); one written on a single line stays on one line.

Formatting first requires the file to **parse** — `doge fmt` on a syntactically
invalid script reports the parser's diagnostic and changes nothing. It never alters
what a script means: the result always lexes to the same token stream, guaranteed by
a check that reports a `very bug. much sorry.` compiler bug rather than emit anything
that would differ.

## Testing

`doge test` runs a Doge test suite and reports aggregate pass/fail in doge-flavored
output. A **test** is a top-level function that takes no arguments and whose name
starts with `test`; its body asserts with `amaze` ([SYNTAX.md](SYNTAX.md) §7). A
`test`-prefixed function that takes arguments is treated as an ordinary helper, not a
test.

```
such test_addition:
    amaze 1 + 1 == 2
wow
```

- `doge test script.doge` runs every test function in that one file.
- `doge test <dir>` discovers every `test_*.doge` file beneath the directory
  (recursively, in path order) and runs each one's tests.

A test file inside a project ([PACKAGING.md](PACKAGING.md)) resolves that project's
dependencies just like `doge bark`/`build`/`check`, so a test may `so <alias>` a
declared dependency, not only a sibling file.

Each test runs on the tree-walking interpreter ([ARCHITECTURE.md](ARCHITECTURE.md)),
so there is no `rustc` build and one test's error never aborts the rest: a failing
`amaze` (or any other catchable runtime error) fails just that test, printed with its
type, message, and `path:line`. `doge test` exits `0` only when at least one test ran
and all of them passed; it exits non-zero if any test fails, any file fails to compile,
or no tests are found at all (`very empty. much untested.`), so CI catches a broken or
empty suite. Tests in one file share that file's top-level state, in the order they are
written. A test file's top-level `so` constants are evaluated once before its tests run
(like an imported module's constants), so they make natural fixtures; the file's other
top-level code is not run under `doge test`.

## Editor integration (language server)

`doge lsp` runs the Doge language server, speaking the Language Server Protocol
over stdin/stdout (`doge lsp --stdio` is the same; LSP clients conventionally
append that flag). Editors spawn it to get:

- **Diagnostics**: the same front end `doge check` runs (`load` + checks), so an
  editor squiggle matches exactly what the CLI reports. Each carries its code, the
  meme headline, the `such fix` hint, its full range, and its severity (a warning
  is a warning); a secondary label (such as `first defined here`) is related
  information. A problem in an imported file is shown on that file, and cleared
  there once fixed; editing a module checks every open file that imports it again.
- **Completion**: Doge keywords, the always-in-scope builtins, `so`-imported
  module members (after `nerd.`), module names (after `so `), and the names in
  scope at the cursor. Candidates come from the same tables the compiler uses.
- **Hover**: a function's or method's header (`such greet much name, mood = "happy"`)
  with the `#` comment lines just above its definition, an object's header and
  `init`, a constant's value, and for a builtin or stdlib member its call shape,
  what it returns, and its STDLIB.md description.
- **Go to definition** and **find references**: names resolve exactly as the
  compiler scopes them, into imported files through `module.name` and keyword
  arguments. References to a top-level function, object, or constant cover every
  `.doge` file in the workspace folders. A method is found through `self.` and
  `super.`; a call on any other value is decided at run time, so it is not listed.
- **Rename**: a variable, parameter, function, object, or constant, in every file
  that names it (keyword arguments included). Doge refuses to rename a builtin, a
  stdlib member, an import (rename the file instead), or a method (its calls are
  found at run time), and refuses a new name that is not a plain name, is a
  builtin, is already defined in that scope, or would capture a use.
- **Outline** (document symbols): functions with their nested functions, objects
  with their methods, constants, and top-level variables.
- **Formatting**: the whole document, exactly as `doge fmt` formats it.

The server reads unsaved buffer text, for the open file and for any open module it
imports. Positions are UTF-8 when the editor offers that encoding and UTF-16
otherwise, so text with emoji lines up either way. A project's dependencies
resolve as `doge build` resolves them: from `doge.lock` and the shared cache. A git
dependency that is not in the cache yet is fetched in the background, with a
progress report, and pinned in `doge.lock`; files of that project are checked
once it lands, and a fetch that fails is shown as the same diagnostic `doge build`
reports. A malformed request gets an `InvalidParams` error, and a doge bug while
answering one is an internal error with the bug report in the server's log; the
server keeps running either way. The VS Code extension under `editors/vscode/`
starts the server automatically; the `doge.serverPath` setting points it at the
`doge` binary (default: `doge` on `PATH`).

## Build cache

The key is a hand-rolled FNV-1a 64-bit hash over what is built: the compiler
version, a hash of the `doge-runtime` source, a hash of the embedded script
lockfile, the generated Rust, the generated `Cargo.toml` (package name left out),
and the `--target` triple. The generated Rust embeds every program file's path and
source lines, so a source, codegen, runtime, dependency, or compiler change misses
the stale entry. The entry's path is canonical, relative to the current directory
when inside it, so `x.doge`, `./x.doge`, and `../dir/x.doge` share one entry.

Each script is a tiny Cargo project at `<cache>/scripts/<hash>/` depending on
`doge-runtime`: by path in a dev checkout while that source still matches the one
`doge` was built from, else the published release of the same version. Only the
runtime features the program needs are on (`howl`'s HTTP client only when some file
imports `howl`); the release profile strips the binary and keeps overflow checks.
Its Cargo.lock is the one `doge` was tested with, embedded in the binary. All
scripts share `<cache>/target`, so the runtime compiles once; git dependencies live
under `<cache>/deps`. A hit needs the binary plus a byte-identical stored
`Cargo.toml` and `src/main.rs`, so collisions and torn writes just rebuild.
Concurrent builds of one script are serialized by an OS lock on `build.lock`,
released if its holder dies; late arrivals reuse the binary (on a terminal, doge
says it is waiting, and prints `such compile. much wait.` before a build).

The cache lives at `$DOGE_CACHE_DIR`, else the platform cache directory:
`~/Library/Caches/doge` on macOS, `%LOCALAPPDATA%\doge` on Windows,
`$XDG_CACHE_HOME/doge` or `~/.cache/doge` elsewhere (`doge cache dir` prints it).
At most once a day a build removes script entries, with their binaries, unused for
30 days. `doge cache clean` removes everything doge stored there; in a
`DOGE_CACHE_DIR` without doge's `CACHEDIR.TAG` it refuses to delete anything.

## Toolchain handling

Building shells out to `cargo`, which needs Rust 1.86 or newer (the workspace
`rust-version`, tested in CI against both the compiler and script builds). Before
a build (never on a cache hit), `doge` runs `rustc -V` (or `$RUSTC -V`) in the
script's cache entry, so it sees the toolchain cargo will use; an older Rust stops
with `very rust. much old.` ([ERRORS.md](ERRORS.md)) and exit status 1 before
cargo starts. A version it cannot read never blocks the build. Cargo's output is
captured to the entry's `build.log`, never shown. A failure is classified: rustc
rejecting the generated Rust is a Doge bug (`very bug. much sorry.`, "Rust never
leaks"), while a missing or failing linker, a network or registry problem, a full
disk, a damaged download, a broken `rustc`, or a missing `--target` is a setup error
with its own headline and fix. If no Rust toolchain is found, the CLI explains how
to install one.
