# Doge CLI

The `doge` binary and its build cache. Internals of the compile pipeline it drives:
[ARCHITECTURE.md](ARCHITECTURE.md).

## Commands

| Command | Effect |
|---|---|
| `doge new <name>` | create a project in a new directory: `doge.toml`, `main.doge`, a `greeting.doge` module with its test `test_greeting.doge`, `README.md`, `.gitignore`; starts a git repository ([Projects](#projects-and-dependencies)) |
| `doge init [path] [--name <name>]` | the same in an existing directory (default `.`), keeping every file already there |
| `doge bark [--locked] [script.doge \| -] [args…]` | compile (cached) and run, forwarding `args…` to the script (`env.args()`); exits with the script's own code. `-` reads the script from stdin; with no path, runs the current project's entry. Options go before the path |
| `doge build [--locked] [-o/--output <path>] [--target <triple>] [script.doge \| -]` | compile (cached) and write the binary to `./<name>` (the package name, or the script stem, or `doge_program` for stdin; `.exe` for Windows), to `<path>`, or into `<path>` when it is a directory. A destination that is one of the program's own files is a usage error, so the binary never replaces its source. `--target` builds for an installed Rust target (`rustup target add <triple>`) |
| `doge check [--locked] [--format text\|json] [--deny-warnings] [paths… \| -]` | parse + checks only, no build: reports every compile error and warning a build would and prints nothing for a clean script. Takes scripts and directories (searched for `*.doge` as [`doge fmt`](#formatting) searches them; a directory with none gets a warning), each diagnostic printed once even when several checked scripts import its file; `-` checks stdin; with no path, the project's entry. With `--format json`, prints each diagnostic as a JSON line on stdout instead ([Diagnostics](#diagnostics)); with `--deny-warnings`, a warning fails the check too (exit 1) |
| `doge fmt [--check] [--diff] [paths… \| -]` | format files and directories in place to canonical style ([Formatting](#formatting)) |
| `doge test [--locked] [--filter <text>] [--nocapture] [--junit <file>] [paths…]` | discover and run test functions, reporting aggregate pass/fail ([Testing](#testing)) |
| `doge update [dependency]` | resolve the project's git dependencies again (all, or the one named) and rewrite `doge.lock` |
| `doge cache clean` \| `doge cache dir` | empty the build cache, or print where it is |
| `doge explain <code>` | print the [error index](../crates/doge-compiler/ERROR_INDEX.md) entry for a diagnostic code (`E0301`) or a runtime error kind (`ValueError`) |
| `doge lsp [--stdio]` | start the language server (LSP over stdin/stdout) for editors: diagnostics, completion, hover, go to definition, references, highlights, rename, outline, formatting |
| `doge repl` (or bare `doge`) | start the interactive interpreter; a bare `doge` with stdin not a terminal runs the piped script instead (`doge < script.doge`, like `doge bark -`) |
| `doge help [command]` | print help for `doge` or one command, as `--help` does |

## Arguments and options

- **Help and version.** `-h`/`--help` on `doge` or after any command prints its help to stdout
  and exits 0, whatever else is on the line (up to `--`, or `bark`'s script, whose arguments are
  its own), so `doge new --help` creates nothing and `doge check --bogus --help` is no usage error. `-V`/`--version`
  prints `doge <version>`.
- **Option syntax.** A long option takes its value after a space or an `=` (`--format json`,
  `--format=json`), a short one after a space or attached (`-o out`, `-oout`). Options may come
  before, between, or after a command's paths, except for `bark`, where everything after the script
  is the script's own. `--` ends the options, so a path may start with `-`
  (`doge fmt -- -odd.doge`); right after `bark`'s script it is dropped, so
  `doge bark script.doge -- --flag` hands the script `--flag`. Giving an option twice is an error.
- **Colour.** `--color auto|always|never` is accepted by `doge` and every command. `auto` (the
  default) colours a stream that is a terminal, with the environment deciding first, in this
  order: a non-empty `NO_COLOR` turns colour off ([no-color.org](https://no-color.org)); a
  `CLICOLOR_FORCE` other than `0` turns it on, even in a pipe; `CLICOLOR=0` or `TERM=dumb` turns it
  off ([bixense.com/clicolors](https://bixense.com/clicolors/)). `always` and `never` win over every
  variable.
  Diagnostics, runtime error reports, usage errors, `doge test`, `doge fmt --diff`, and help are
  coloured.
- **Symbols.** `doge test` marks results with `✓`/`✗` when stdout is a terminal that shows
  Unicode: a Windows console, or elsewhere a locale (the first set of `LC_ALL`, `LC_CTYPE`, `LANG`)
  naming UTF-8. Otherwise, including in pipes and CI logs, it prints `ok`/`FAILED`.
- **Mistakes.** An unknown command or option, a missing or extra argument, or a bad or empty value is a
  usage error: `very usage. much confuse.` on stderr with the command's usage line and, for a near
  miss, a `did you mean` fix (`doge barc` suggests `doge bark`; a `.doge` file suggests `doge bark`).
  A path that is a directory, missing, unreadable, or not UTF-8 is reported as exactly that.

### Exit codes

| Code | Meaning |
|---|---|
| `0` | success: the script ran cleanly, the check passed, every test passed, nothing needed formatting |
| `1` | failure: a compile error (or a warning under `check --deny-warnings`), an uncaught runtime error, a failed or missing test, a file `fmt --check`/`--diff` would change, a project, file, or toolchain problem |
| `2` | usage error: the arguments do not fit the command |
| `101` | a doge bug (`very bug. much sorry.`): a panic, or generated Rust that failed to build |
| `128 + N` | `doge bark`'s script was killed by signal `N`; `141` when the reader of its output went away |
| any other | `doge bark` exits with the script's own code (`env.exit(code)`) |

## Diagnostics

Every compile error and warning a run finds prints to stderr in the [ERRORS.md](ERRORS.md) shape,
in file and position order; past 20 errors the report stops with a note counting the rest. One
blank line separates each report from the one before it (a warning and the runtime error after it,
one file's diagnostics and the next file's); `doge bark` also ends the reports before the script
runs with one, as the script reports its own errors. Any
error makes the command exit 1. A warning never does (`doge check --deny-warnings` aside) and never
changes stdout: `doge check`, `bark`, `build`, `test`, and the REPL all print it and go on. A git
dependency's warnings are not shown ([PACKAGING.md](PACKAGING.md#dependencies)). Colour
marks the headline, underlines, and hint as `--color` decides ([Arguments and options](#arguments-and-options)).
An uncaught runtime error is coloured the same way, whether `doge bark` (either engine),
`doge test`, or the REPL prints it. A built binary run on its own has no `--color` and follows
the same environment rule as `auto` ([Arguments and options](#arguments-and-options)).

`doge check --format json` (or `--format=json`) writes every diagnostic to stdout as one JSON line
each, with no limit, and nothing for a clean script:

```json
{"code":"E0301","severity":"error","headline":"very unknown. much name.","message":"doge does not know the name x","hint":"declare it first: such x = …","file":"a.doge","range":{"start":{"line":1,"column":6,"offset":5},"end":{"line":1,"column":7,"offset":6}},"labels":[],"suggestion":null}
```

`severity` is `error` or `warning`. Lines and columns are 1-based (columns count characters),
`offset` is in bytes, `end` is just past the range, and each label has a `message` and `range`.
`suggestion` is `null` or a machine-applicable fix: replacing `range` with `replacement` gives the
code its `message` describes.
`range` is `null` for a whole-file problem. A problem in `doge.toml`, `doge.lock`, or a dependency
found while resolving the project prints the same way; one with no file (no project found, a
missing script) stays a text report on stderr. `doge check --ast` (a debugging aid,
left out of `--help`) prints the parsed syntax tree of a clean script.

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

`doge new <name>` creates a project in a new directory `<name>`: a `doge.toml` manifest, a
runnable `main.doge` that imports a sample `greeting.doge` module, its test
`test_greeting.doge`, a `README.md`, and a `.gitignore` that ignores the binary `doge build`
writes (`/<name>` and `/<name>.exe`). `doge init [path]` does the same in an existing directory
(the current one by default), named after the directory unless `--name <name>` says otherwise; it
refuses a directory that already has a `doge.toml`, never overwrites a file, writes the sample
only when none of its three files exist, and adds only the missing lines to an existing
`.gitignore`. The name follows the package-name rule: a letter, then letters, digits, `-`, and
`_`, so it is one new directory here and never reads as an option; `doge new 9lives` is refused
with a valid name to use instead. Both run `git init` when git is installed and the project is
not already inside a git work tree, and skip it silently otherwise.

Inside a project, `doge bark`/`build`/`check` run without a script path (using
`[package].entry`), `doge fmt` and `doge test` default to the project directory, and `doge build`
names the binary after the package. A project declares dependencies (local `path` or `git`) that
`so <alias>` then imports. `--locked` (on `bark`, `build`, `check`, `test`) turns any change
`doge.lock` would need into an error, for CI. The full story (manifest format, dependency sources,
the `doge.lock` lockfile, install and sharing) is in [PACKAGING.md](PACKAGING.md).

## REPL

`doge repl`, or running `doge` with no arguments on a terminal, starts an interactive session.
When stdin is not a terminal, a bare `doge` runs stdin as a script instead (`doge < script.doge`,
`echo 'bark 1' | doge`), exactly as `doge bark -` does: compiled and cached, named `<stdin>` in
its errors, with the dependencies of the project around the current directory.
Unlike `bark`/`build`, it never invokes `rustc`: each entry is parsed, checked, and
evaluated by the tree-walking interpreter ([ARCHITECTURE.md](ARCHITECTURE.md)), so
results appear instantly. The interpreter runs the same `doge-runtime` a compiled
program does, so behaviour is identical: every `examples/*.doge` produces the same
output through both engines (an enforced test).

- **Prompts and echo.** `doge> ` for a new entry, `...   ` while a construct is
  still open. A bare expression shows its value in literal form: `1 + 2` shows `3`,
  `"a" + "b"` shows `"ab"` (quoted and escaped, so it reads back as the same Str);
  a `none` result shows nothing. A statement like `bark x` or `such x = …` prints
  only what it would in a script.
- **Multi-line input.** An entry runs as soon as it is complete, and one that is not
  finished on its line keeps reading: an open bracket or `"""` string runs once it
  closes. A `such …:` function or `many …:` object is open until its `wow`, and a blank
  line inside it is kept; the `wow` that closes it runs it, so the next line is an
  entry of its own. A complete `if`/`for`/`while`/`pls` block may still grow an
  `elif`, `else`, `oh no`, or `anyway`, so it runs at a **blank line**, or at the next
  line that starts at the left edge with anything else; that line is then an entry of
  its own. Piped input of any length reads in time proportional to its size.
- **Pasting.** Pasted text arrives as one block and runs as one snippet once it is
  complete, blank lines and all, so a function may call one defined later in the
  paste. A script's closing `wow` ends the pasted snippet and the session goes on.
  A syntax error inside a construct is reported once the construct ends.
- **Line editing.** Arrow keys, Emacs-style editing keys, and `Ctrl-R` history
  search. **Tab** completes keywords, builtins, stdlib members, the session's names,
  and the members of an imported module; at the start of a line it indents. A
  finished entry goes into the history as a whole, so recalling it brings back every
  line of a construct.
- **History.** The last 1000 entries are kept across sessions in
  `$XDG_STATE_HOME/doge/repl_history` (else `~/.local/state/doge/repl_history`) on
  Linux and other Unix, `~/Library/Application Support/doge/repl_history` on macOS,
  and `%LOCALAPPDATA%\doge\repl_history` on Windows. `DOGE_HISTORY` names another
  file; set to the empty string, no history is kept.
- **Session state.** Bindings persist across entries; a later entry may use or
  redefine an earlier one (`such` variables, `so` constants, functions, and objects can be redeclared,
  and the newest declaration wins; a `so` constant, wherever it is declared, still
  cannot be reassigned). An object keeps the parent and the constants it was defined
  with, even after its name or its parent's name is reused. A loop variable or caught
  error name stays inside its block, as in a script. `so nerd` makes a stdlib
  module available, and `so helper` imports `helper.doge` from the current directory
  (or a project dependency, or `so "lib/x.doge"` by path), as a script there would. A
  module loads once per session; importing it again reuses it, and `:reload` loads
  it fresh. `pack.zoom` works as in a script.
- **Checked like a build.** An entry is checked against everything the session
  defined so far, so a call to an earlier function, object, or module gets the same
  arity and keyword-argument errors a build reports.
- **Errors don't end the session.** A syntax, check, or runtime error is reported in
  the usual doge-flavored form ([ERRORS.md](ERRORS.md)) and the prompt returns. Each
  entry is a file of its own, `<repl-1>`, `<repl-2>`, …, so an error inside a
  function entered earlier shows that function's line. A failed entry keeps what ran
  before the error and the functions and objects it defines; a variable it would
  have declared later is not left behind, and neither is an object whose constants
  never ran. Warnings print too, except an unused
  import (an entry's `so` line is for later entries); they never fail an entry.
- **Ctrl-C** while a snippet runs stops it (`very interrupt. much stop.`) and the
  prompt returns; `pls`/`oh no` cannot catch it. A snippet waiting (`nap.rest`,
  `pack.fetch`, `pack.sniff`, a `howl` socket or request, `chase.run`, which ends the
  command) stops within a moment, and so do the pups the session started. At the
  prompt, Ctrl-C clears the line. `gib()` and `env.slurp()` read with the same line
  editor (`env.slurp()` until Ctrl-D), and Ctrl-C there stops the snippet too; on a
  terminal the editor cannot drive (`TERM=dumb`), once the line ends. A pup's `gib`
  stops at once as well, and the line it was waiting for is the next entry, read
  without line editing.
- **Commands.**

  | Command | Does |
  |---|---|
  | `:help` | list the commands |
  | `:load <file>` | run a script in the session, as one snippet, with the modules it imports (resolved from the script's directory and project) |
  | `:reload` | import the session's user modules again, fresh from disk; values made from the old ones keep their old code |
  | `:reset` | forget everything and start a fresh session |
  | `:quit` | leave |

  Typing `exit`, `quit`, or `help` alone or called (`exit()`), when the session has no
  name of its own by that word, prints which command to use instead. A mistyped
  command suggests the closest one (`:q` and `:relaod` suggest `:quit` and `:reload`).
- **Leaving.** Type `wow` on its own line, `:quit`, or press Ctrl-D on an empty line.
  The session exits with status 0; a snippet that calls `env.exit(code)` ends the session
  with that code once its output is written and the history saved, and nothing after it
  runs. A pup that calls it ends the session before the next entry runs.
- **Input that is not a terminal** (a pipe or a file, `doge repl < session.doge`) is
  evaluated the same way, line by line, without the banner or prompts: values still
  echo on stdout and errors go to stderr. A construct still open at the end of the
  input runs then. The exit status is the code of an `env.exit`, else 1 if any entry
  failed, else 0.

## Formatting

`doge fmt` rewrites files in canonical style. It takes any number of files and directories; a
directory is searched for `*.doge` files, skipping hidden entries (a name starting with `.`),
`target/` directories, and symbolic links to directories; a directory with no `*.doge` file gets
a warning on stderr naming it (`very folder. much empty. (warning)`), which does not fail the run.
With no path it formats the project around the current directory (the directory holding
`doge.toml`), else the current directory. It
prints `such format: <path>` for each file it changed and never touches an already formatted
one. A file is replaced whole: the new text goes to a temporary file in the same directory, which
is renamed over the old one with its permissions (through a symbolic link, the target is
replaced and the link stays). A file you may not write is reported, not replaced. Line endings
are kept: a file whose first line ends in CRLF stays CRLF, any other is written with LF.

- `doge fmt -` formats stdin to stdout (and takes no other path).
- `--check` writes nothing; it exits 1 and lists every file that needs formatting, for CI.
- `--diff` writes nothing; it prints a unified diff (`diff -u`, three lines of context) of each
  such file on stdout and exits 1, as `--check` does.

A file that does not parse is reported and left alone, the rest are still formatted, and the
command exits 1.

The formatter works on the token stream, not the AST, so it preserves every `#`
comment (own-line and trailing). It only normalizes whitespace; it never adds or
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

Formatting first requires the file to **parse**: `doge fmt` on a syntactically
invalid script reports the parser's diagnostic and changes nothing. It never alters
what a script means: the result always lexes to the same token stream, guaranteed by
a check that reports a `very bug. much sorry.` compiler bug rather than emit anything
that would differ.

## Testing

`doge test` runs a Doge test suite and reports aggregate pass/fail in doge-flavored
output. A **test** is a top-level function that takes no arguments and whose name
starts with `test`; its body asserts with `amaze` ([SYNTAX.md](SYNTAX.md) §7). A
`test`-prefixed function that takes arguments is not run: `doge test` warns about it
(`very test. much skip.`) so a test never goes missing silently.

```doge
such test_addition:
    amaze 1 + 1 == 2
wow

wow
```

- `doge test file.doge` runs every test function in that one file.
- `doge test <dir>` discovers every `test_*.doge` file beneath the directory (recursively, in path
  order, skipping hidden entries, `target/` directories, and symbolic links to directories, so a
  link cycle never loops). Several paths may be given.
- `doge test` with no path searches the project around the current directory (the directory
  holding `doge.toml`), else the current directory. Files are shown relative to the current directory,
  through `..` when the project root lies above it.
- `--filter <text>` runs only the tests whose name contains `<text>` (case-sensitive); the
  totals count the rest as filtered out, and a filter that matches nothing is an error.
- `--nocapture` lets every test's output through as it runs. Without it, what a test prints with
  `bark` is captured and shown only under that test's failure.
- `--junit <file>` also writes the results as JUnit XML, the format CI services read: one
  `<testsuite>` per file, a failed `amaze` as a `<failure>`, any other error (and a file that
  does not compile) as an `<error>`, and a test's captured output as `<system-out>`.

A test file inside a project ([PACKAGING.md](PACKAGING.md)) resolves that project's
dependencies just like `doge bark`/`build`/`check`, so a test may `so <alias>` a
declared dependency, not only a sibling file.

Each test file runs on the tree-walking interpreter ([ARCHITECTURE.md](ARCHITECTURE.md)), so
there is no `rustc` build. Its top-level code runs first, as `doge bark` would run it, so its
`so` constants and `such` variables make natural fixtures; then its tests run in the order they
are written and share that state. A failing `amaze` (or any other catchable runtime error) fails
just that test: a line marks it as it finishes, and after the run each failure is printed as an
uncaught runtime error is ([ERRORS.md](ERRORS.md)): its error type, the failing expression's
`path:line:column` with a caret and the message, the calls that led there, then its captured
output. An error in the top-level code fails the file under the name `(top level)`. A test that
calls `env.exit` fails too, reported as `very exit. much early.` at the call, without ending the
run.
`doge test` exits `0` only when at least one test ran and all of them passed; it exits 1 if any
test fails, any file fails to compile, or no tests are found at all
(`very empty. much untested.`), so CI catches a broken or empty suite.

## Editor integration (language server)

`doge lsp` runs the Doge language server, speaking the Language Server Protocol
over stdin/stdout (`doge lsp --stdio` is the same: LSP clients conventionally
append that flag). It exits 0 after the client's `shutdown` and `exit`, and 1 when
`exit` comes without `shutdown` or the client closes stdin, as the protocol asks. Editors
spawn it to get:

- **Diagnostics**: the same front end `doge check` runs (`load` + checks), so an
  editor squiggle matches exactly what the CLI reports: every error and warning.
  Each carries its code, the meme headline, the `such fix` hint, its full range,
  and its severity (a warning is a warning; unused and unreachable code is faded,
  and a deprecated call struck through); a secondary label (such as `first
  defined here`) is related information. A problem in an imported file is shown
  on that file, and cleared there once fixed; editing a module checks every open
  file that imports it again.
- **Completion**: Doge keywords, the always-in-scope builtins, the members of an
  imported stdlib module, user module, or dependency (after `nerd.` or `helper.`, a
  deprecated one struck through; after `helper.Point.` or `Point.`, a class's
  constants), module names after `so ` (the stdlib, the `.doge` files beside the
  file, the project's dependencies), and the names in scope at the cursor (a loop
  variable only in its loop, a caught error's name only in its handler). Candidates
  come from the same tables and loader the compiler uses.
- **Hover**: a function's or method's header (`such greet much name, mood = "happy"`)
  with the `#` comment lines just above its definition, an object's header and
  `init`, a constant's value, and for a builtin or stdlib member its call shape,
  what it returns, and its STDLIB.md description.
- **Go to definition**, **find references**, and **document highlights**: every
  name means what the compiler's resolver binds it to, into imported files through `module.name`,
  `module.Class.CONST`, and keyword arguments. References to a top-level function, object, or constant cover every
  `.doge` file in the workspace folders. A method is found through `self.` and
  `super.`; a call on any other value is decided at run time, so it is not listed.
  Highlights mark each place in the file that binds or assigns the name as a write
  and every other use as a read.
- **Rename**: a variable, parameter, function, object, or constant, in every file
  that names it (keyword arguments included). Doge refuses to rename a builtin, a
  stdlib member, an import (rename the file instead), a method, or a class
  constant (calls and reads through an object are found at run time), and refuses
  a new name that is not a plain name, is a builtin, a built-in class (`Error`),
  or `self`, is already defined in that scope, would make a use of the renamed
  name mean another binding, or would make a use of another binding of the new
  name mean the renamed one.
- **Outline** (document symbols): functions with their nested functions, objects
  with their methods, constants, and top-level variables.
- **Formatting**: the whole document, exactly as `doge fmt` formats it.
- **Quick fixes**: a diagnostic whose fix is one unambiguous edit (the corrected
  line `doge check` shows, the `suggestion` of `--format json`) offers that edit as
  a code action: a misspelt name or keyword, another language's spelling, a `def`
  or `class` header, a stray `;` or `:`, an unused local renamed to `_name`, an
  unused import's line removed, a deprecated member's call rewritten. It is the
  diagnostic's only fix, so it is marked preferred and an editor's auto fix
  applies it. A fix is offered only while the
  buffer is the text its diagnostic was found in, and only to an editor that takes
  code action literals.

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
the `--target` triple, and the user's `RUSTFLAGS`. The generated Rust embeds every
program file's path and source lines (without comments), so a source, codegen,
runtime, dependency, or compiler change misses the stale entry. A script outside
any project is named by its canonical path relative to the current directory when
inside it, so `x.doge`, `./x.doge`, and `../here/x.doge` share one entry, and by
the path as given otherwise; a project's files are named by their path inside the
project, a dependency's under `<name>-<version>/`. Runtime error reports and
`err.file` use these names in both engines; compile diagnostics name the path the
file was read from.

Each script is a tiny Cargo project at `<cache>/scripts/<hash>/` depending on
`doge-runtime`: by path in a dev checkout while that source still matches the one
`doge` was built from, else the published release of the same version. Only the
runtime features the program needs are on (`howl`'s HTTP client only when some file
imports `howl`); the release profile strips the binary, keeps overflow checks, and
splits code generation into 16 units, so a large program builds on every core.
Its Cargo.lock is the one `doge` was tested with, embedded in the binary. Cargo runs
with `CARGO_ENCODED_RUSTFLAGS` set to a `--remap-path-prefix` for the cargo home, the
Rust toolchain, the cache, and the runtime source, followed by the user's own
`RUSTFLAGS` (rustflags from cargo config files do not apply), so a binary names no
directory of the machine that built it. All
scripts share `<cache>/target`, so the runtime compiles once; git dependencies live
under `<cache>/deps`. A hit needs the binary plus a byte-identical stored
`Cargo.toml` and `src/main.rs`, so collisions and torn writes just rebuild.
Concurrent builds of one script are serialized by an OS lock on `build.lock`,
released if its holder dies; late arrivals reuse the binary (on a terminal, doge
says it is waiting, and prints `such compile. much wait.` before a build).

The cache lives at `$DOGE_CACHE_DIR` (a relative one is taken from the current directory), else the platform cache directory:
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

## Environment

| Variable | Effect |
|---|---|
| `DOGE_CACHE_DIR` | where the build cache lives ([Build cache](#build-cache)) |
| `DOGE_HISTORY` | the REPL history file; empty keeps no history ([REPL](#repl)) |
| `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, `TERM` | whether `--color auto` colours output ([Arguments and options](#arguments-and-options)) |
| `LC_ALL`, `LC_CTYPE`, `LANG` | whether `doge test` marks results `✓`/`✗` or `ok`/`FAILED` ([Arguments and options](#arguments-and-options)) |
| `RUSTC` | the `rustc` whose version is checked before a build ([Toolchain handling](#toolchain-handling)) |
| `RUSTFLAGS` | extra rustflags for script builds, after doge's own ([Build cache](#build-cache)) |
