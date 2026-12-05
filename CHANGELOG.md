# Changelog

All notable changes to Doge are recorded here. The format follows
[Keep a Changelog 1.1](https://keepachangelog.com/en/1.1.0/), and Doge uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0 a minor release may break
programs; every such change is marked **Breaking** with what to do instead. Releases up to 0.3.6
are described on the [GitHub releases page](https://github.com/DogeLanguage/doge/releases).

## [Unreleased]

### Fixed

- A Decimal multiplied by one keeps its scale again, and a power of a scaled one now keeps its
  scale too: a product's scale is the sum of its operands' and `d ** n` has n times `d`'s, so
  `dec("2.50") * 1` is `2.50` and `dec("1.00") ** 2` is `1.0000`. `dec("1.00") ** <huge>` is now
  a catchable `Overflow`, like any other scaled base.
- Every Decimal result now takes the scale SYNTAX.md §3 gives its operation, a zero included:
  `dec("2.5") - dec("0.00")` is `2.50` (it was `2.5`, while `+` gave `2.50`), `dec("0.00") / 5`
  is `0.00` (it was `0e-104`), and `nerd.round(dec("0.0001"), 2)` is `0.00` (it was `0`).

## [0.4.0] - 2026-12-05

### Added

#### Language

- Lambdas: `much x, y: x + y` (or `much: 42`) is a function value whose body is one expression,
  with a function header's defaults and `many rest`. It captures like a nested function and prints
  as `<function much (line 4)>`.
- Comprehensions: `[x * 2 for x in xs if x > 0]`, `{k: v for k, v in d.items()}`, and
  `{len(w) for w in words}` build a List, Dict, or Set from any number of `for` clauses and `if`
  filters. Their variables live only inside them.
- Spread at a call site: `f(1, many xs)` passes a List's items as separate arguments, for every
  kind of call, `super` included.
- Keyword arguments on every call: methods (`shibe.greet(times = 2)`), `super.init(name, mood =
  "sleepy")`, lambdas, nested functions, function values, bound methods, and after a spread. A
  call through a value binds them when it runs; a keyword that names no parameter or fills one
  twice is then a catchable `TypeError` worded as the compile-time error.
- Optional parameters of builtins, collection methods, and stdlib functions take keyword
  arguments: `sorted(xs, reverse = true)`, `s.pad_start(8, fill = "0")`, `d.get(k, default = 0)`,
  `nerd.round(x, digits = 2)`. Required ones stay positional.
- `anyway`, a cleanup block after `pls` (and its `oh no`) that runs once on every way out: a caught
  or uncaught error, `return`, `bork`, or `continue`. A bare `oh no!` catches without binding a
  name.
- Error classes: `Error` is a built-in class and every runtime error kind (`KeyError`,
  `ValueError`, …) a built-in class inheriting it. `many DogMissing much Error:` makes your own,
  `bonk DogMissing("walter")` raises it, `oh no err!` binds that same object with its fields, and
  `isa(err, KeyError)` catches a whole family. Every error has a read-only `err.hint`, the
  `such fix:` text or `none` (#83). `NameError` is a new kind: a function reading a global before
  the top-level line that sets it has run.
- Class constants (`so NAME = value` in a class body, read as `Point.NAME` or `self.NAME`,
  inherited and redefinable), empty class bodies, and parents from an imported module
  (`many Square much shapes.Shape:`). `super` works inside a function, lambda, or comprehension
  written in a method.
- The display hook `such show:` decides how `bark`, `str()`, interpolation, collections, the REPL,
  and a raised error show an object; `such equals much other:` decides `==`, `!=`, and List `in`,
  `count`, `index_of`, and `remove`.
- Import aliases: `so nerd aka n` and `so "lib/shibe-math.doge" aka shibe` bind only the alias.
  `aka` is a new keyword.
- A Set type: `{1, 2}` literals, `set()` and `set(items)`, the methods `add`, `remove`, `clear`,
  `copy`, and `is_subset`, and the operators `|`, `&`, `-`, and `^`. A Set is insertion-ordered
  and its `==` ignores order.
- Dict keys may be an Int, Bool, or `none` as well as a Str (`{1: "one", true: "yes"}`); any
  other key is a catchable `TypeError`.
- Raw strings `r"…"` (no escapes, no holes), multiline strings `"""…"""` and `r"""…"""` whose
  closing `"""` sets the indentation every line loses, and format specs in interpolation holes:
  `"{price:,.2f}"`, `"{n:>6}"`, `"{x:08x}"`, `"{share:.1%}"`.
- Number literals in hex, octal, and binary (`0xff`, `0o755`, `0b1010`), `_` between digits
  (`1_000_000`), and exponents (`1e300`, `2.5e-3`, `6.02e+23`, always a Float).
- `<`, `<=`, `>`, and `>=` compare two Lists in the order `sort` gives them (`[1, 2] < [1, 3]`).
- A List or Dict that holds itself prints the loop as `[1, [...]]` or `{"me": {...}}` instead of
  recursing forever.

#### Builtins and methods

- `type(x)` names a value's type as a Str (`"Int"`, an object's class name), and `isa(x, Class)`
  follows inheritance (#84).
- `sorted(items, key, reverse)`, `sum(items)`, `min(items, key)`, `max(items, key)`,
  `enumerate(items, start)`, `zip(xs, ys, …)` (stopping at the shortest), `list(items)`, and
  `char(n)`, each taking anything a `for` loop walks where it takes items.
- `range(a, b, step)`, counting by `step`, down when it is negative.
- `int(text, base)` reads digits in base 2 to 36 (`int("ff", 16)`).
- Str methods: `split()` on whitespace and `split(sep)`, `lines()`, `trim()`, `trim_start()`,
  `trim_end()`, `starts_with(prefix)` and `ends_with(suffix)` (#82), `index_of(sub, start)`,
  `count(sub)`, `replace(old, new)`, `upper()`, `lower()`, `pad_start`/`pad_end`/`center(width,
  fill)`, `code()`, `is_digit()`, `is_alpha()`, `is_alnum()`, `is_space()`, `is_upper()`,
  `is_lower()`, and `from_b64url()`; `parts.join(sep)` joins a List of Strs.
- List methods `pop(index)`, `extend(items)`, `copy()`, `count(x)`, `index_of(x, start)` (a
  negative `start` counts from the end), and `sort(key, reverse)`, which keeps equal elements in
  their order when it sorts descending.
- Dict methods `get(key, default)`, `pop(key)` and `pop(key, default)`, `copy()`, and
  `update(other)`.
- Bytes methods `index_of(needle, start)` and `b64url()`.

#### Standard library

- `nerd.log` (any base), `exp`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `isnan`,
  `isinf`, and the constants `inf` and `nan`; `nerd.round(x, digits)` rounds to that many places
  and keeps `x`'s type.
- `env.exit(code)`, `env.whine(x)` (a line to stderr), and `env.slurp()` (all remaining stdin).
- `crypto.sha512`, and `crypto.hash_password` and `crypto.verify_password` (Argon2id).
- `chase.run` options: `"timeout"`, `"cwd"`, `"env"`, and `"bytes"`, and Bytes as `stdin`.
- `howl.request` options `"timeout"` (for the whole request), `"max_bytes"`, and `"bytes"`;
  request headers are checked before sending, so a line break that would inject a header is a
  `ValueError`. The proxy variables (`https_proxy`, `http_proxy`, `no_proxy`) are honoured.
- `pack.close(bowl)` and a `secs` timeout on `pack.sniff`; `sniff` raises once no writer is left
  instead of waiting forever.

#### Tools

- `doge update [dependency]` resolves git dependencies again and rewrites `doge.lock`, and
  `--locked` on `bark`, `build`, `check`, and `test` refuses to change it.
- `doge build -o/--output <path>` and `--target <triple>`.
- `doge cache clean` and `doge cache dir`. A build removes, at most once a day, cache entries
  unused for 30 days, and `doge cache clean` refuses a `DOGE_CACHE_DIR` that lacks doge's
  `CACHEDIR.TAG`.
- `doge explain <code>` prints what a diagnostic code (`E0301`) or runtime error kind
  (`ValueError`) means and how to fix it.
- `doge init` makes an existing directory a project; `doge new` and `doge init` also write a
  sample module with its test and a `README.md`, and start a git repository.
- `doge --help`, `doge <command> --help`, `doge help [command]`, and `doge --version`; options take
  `--flag=value` or `--flag value`, `--` ends options, and a mistyped command or option is a usage
  error (exit 2) with a `did you mean` fix.
- `doge check` takes several scripts and directories (#86), `--format json` (one JSON line per
  diagnostic, with its machine-applicable `suggestion`), and `--deny-warnings`.
- `doge fmt` takes several files and directories (default: the project), formats stdin with `-`,
  and prints a unified diff with `--diff`.
- `doge test` runs every `test_*.doge` file in the project when given no path, and takes
  `--filter`, `--nocapture`, and `--junit <file>`.
- `doge bark -` and a bare `doge` with piped stdin (`doge < script.doge`) run the script on stdin.
- `--color auto|always|never` on every command.
- The manifest's optional `doge = ">=0.4"` names the doge versions a project builds with; another
  version stops with `very doge. much old.` (or `much new.`).
- `doge repl` is a full line editor: arrow and Emacs keys, `Ctrl-R` search, Tab completion, and
  history kept across sessions (`DOGE_HISTORY` overrides where). It has the commands `:help`,
  `:load <file>`, `:reload`, `:reset`, and `:quit`, imports your own modules, runs `pack.zoom`,
  and Ctrl-C stops a running snippet (waits included) while keeping the session.
- The language server answers hover, go to definition, find references, document highlights,
  rename, the document outline, whole-document formatting, and quick fixes for every one-edit
  diagnostic fix. It negotiates UTF-8 positions and syncs edits incrementally.
- The VS Code extension is attached to each release (`doge-vscode-<version>.vsix`, its version
  following doge's), with those features, a restart command, a `doge.trace.server` setting,
  install instructions when `doge` is missing, Workspace Trust support, and indentation-aware
  editing.

#### Diagnostics

- Every compile diagnostic has a code (`E0301`), a range under the caret, labels, and an entry in
  the error index that `doge explain` prints.
- Every compile error in one run: the lexer, parser, and checker recover, so `doge check`, `bark`,
  `build`, `test`, the REPL, and the language server report every problem in file order. A text
  report stops after 20 errors with a count of the rest.
- Warnings (`W` codes) for code that can never run, an unused import, an unused local or
  comprehension variable, and a binding that takes a builtin's name (W0303). They print to stderr
  and never fail a run.
- "Did you mean" hints for misspelt names, builtins, module members, methods reached by `super`,
  parents, and keywords; a missing `so` line for a stdlib module; and doge spellings for another
  language's syntax and common slips (`print(x)`, `&&`, `else if`, `x++`, `null`, `try:`,
  `[1 2]`, `bark 1, 2`, `x ? 1 : 2`, `f(*xs)`, …). A one-edit fix is shown as the corrected line.
- An uncaught runtime error names its type, points a caret at the expression that failed with its
  `file:line:column`, lists the calls that led there (recursion collapsed), and ends with a
  `such fix:` hint where one exists, coloured like a compile error on a terminal. A runtime
  argument-count error carries the call shape as its hint, and `" ".join(xs)` or a Str method
  read without its call (`s.upper`) hints the fix.
- Code nested more than 200 levels deep is a compile error (`very deep. much nest.`, E0212).

#### Distribution and docs

- Prebuilt `doge` binaries for Linux on x86_64 and aarch64 (static musl, plus x86_64 glibc 2.35 or
  newer), macOS on Apple silicon and Intel, and Windows on x86_64, installable with
  `cargo binstall dogelang`. Each release ships `SHA256SUMS` and build provenance attestations,
  each archive carries `LICENSE` and `THIRD-PARTY-LICENSES`, and each binary embeds its dependency
  list for `cargo audit bin`.
- A tutorial (`docs/TUTORIAL.md`), how-to recipes (`docs/HOWTO.md`), the complete grammar in ISO
  EBNF (`docs/GRAMMAR.md`), `SECURITY.md` with private vulnerability reporting,
  `CONTRIBUTING.md`, a code of conduct, and issue forms.

### Changed

- **Breaking:** the minimum supported Rust is 1.86 (was 1.74); an older toolchain stops with
  `very rust. much old.`. Run `rustup update stable`.
- **Breaking:** `aka` and `anyway` are keywords: rename a variable, function, or field with
  either name.
- **Breaking:** a method named `show` with parameters, or `equals` without exactly one, no longer
  compiles, and a `show` that prints instead of returning its text makes `bark obj` a
  `TypeError`: these names are the display and equality hooks. Rename the method, or make `show`
  return the text.
- **Breaking:** a second `such` of a name its scope may already hold is an error (E0302) instead
  of a reassignment; drop `such` to reassign. Declaring it on separate branches stays fine.
- **Breaking:** a variable read where some path has not set it is a compile error (E0311) instead
  of reading `none`. Declare it before the block (`such found = none`) and assign it inside.
- **Breaking:** a loop variable or a caught error's name exists only inside its loop or handler,
  and may not reuse a name of its scope (E0302). Read a value after the loop through a variable
  declared before it.
- **Breaking:** a binding with a builtin's name means that binding in its whole scope, with
  warning W0303: after a top-level `such len = 3`, calling `len` in any function of the file
  fails. Rename the binding to keep the builtin. A binding named like a built-in class (`Error`,
  `KeyError`) shadows it the same way.
- **Breaking:** a `so` constant cannot be bound again in its scope (E0304); pick another name.
- **Breaking:** a caught error is an object of its error class: `type(err)` is its class name
  (`"KeyError"`) instead of `"Error"`, two errors are equal only when they are the same object,
  and inside a List or Dict an error shows as `<KeyError: message>`. Compare `err.type` or use
  `isa(err, KeyError)`.
- **Breaking:** `err.message` states only what went wrong; the fix moved to `err.hint` and shows
  as `such fix:` when the error goes uncaught (`int("0xff", 16)`, `roll.int(6, 1)`,
  `fetch.read` of binary data, …). Code that matched the old message text must drop the fix part.
- **Breaking:** `range(...)` is a lazy Range, not a List: `bark range(3)` prints `range(0, 3)`,
  `range(3) == [0, 1, 2]` is `false`, and a Range has no List methods. `for`, `len`, `in`,
  indexing, and slicing work as before; write `list(range(n))` where a List is needed.
- **Breaking:** `List.index_of` gives `none` when the item is absent instead of raising a
  `ValueError`: test the result with `== none`.
- **Breaking:** `x in d` on a Dict with an `x` that cannot be a key (a Float, a List, …) is a
  catchable `TypeError` instead of `false`; convert first with `int(x)` or `str(x)`.
- **Breaking:** `x.name(args)` calls a field holding a function, or a class constant read through
  an object, before a method of that name. Rename a field that shares a method's name to keep
  calling the method.
- **Breaking:** a Str inside a List or Dict prints as an escaped literal (`bark ["a\"b"]` prints
  `["a\"b"]`), in `bark`, `str()`, and interpolation. Print the items themselves to get their raw
  text.
- **Breaking:** a decimal Int with a leading zero (`010`) is a compile error; write `0o10` or
  `10`. A number glued to a keyword (`1if`) is one too; put a space between.
- **Breaking:** math that mixes an Int with a Float stays exact or raises a catchable `Overflow`;
  it never turns a huge Int into infinity. `Int / Int` divides exactly and rounds once
  (`10 ** 400 / 10 ** 399` is `10.0`), and `float()` and `nerd` functions given an Int or Decimal
  past the Float range raise `Overflow`.
- **Breaking:** a Decimal and a Float compare exactly: `dec("0.1") == 0.1` is `false` (the Float
  is a hair above one tenth). Convert first to compare in one type (`dec(0.1) == dec("0.1")`).
  Sorting, `min`, `max`, and List `<` accept Decimals beside Floats.
- **Breaking:** NaN follows IEEE 754: `<`, `<=`, `>`, and `>=` with a NaN are `false` instead of
  a `TypeError`, and sorting puts NaN after every other number. `int()` of NaN is a `ValueError`
  and of infinity an `Overflow`.
- **Breaking:** an Int or Decimal result larger than 32 MiB (about 80 million digits), and a
  `range`, repetition, or `crypto.token` size too large to allocate, raise a catchable `Overflow`
  instead of exhausting memory; `crypto.token` takes at most 1 MiB per call.
- **Breaking:** two bound methods are equal only when bound to the very same List or Dict.
- **Breaking:** `nap.parse` reads RFC 3339 (`Z` or a numeric offset, optional fraction) and
  rejects text without a zone and dates that do not exist (`2024-02-31`); `nap.stamp` raises a
  `ValueError` for a year outside 0000 to 9999. Add the zone to the text you parse.
- **Breaking:** `json.parse` rejects a number with a leading zero (`01`), as RFC 8259 asks.
- **Breaking:** `doge check`, the language server, and the REPL report every call error a build
  reports (argument counts, keyword arguments, module members, `super`), so they reject programs
  they used to accept.
- **Breaking:** `doge check` prints nothing for a clean script instead of its syntax tree; rely
  on the exit status (`doge check --ast` still prints the tree).
- **Breaking:** `doge test` runs a test file's top-level code before its tests, and captures what
  a test prints, showing it only when that test fails (`--nocapture` shows all). Move code that
  must not run under `doge test` into a function.
- **Breaking:** a bare `doge` with piped stdin runs it as a script instead of starting the REPL;
  run `doge repl` to drive the REPL from a pipe.
- **Breaking:** `doge.toml` is validated: `version` must be SemVer, `name` a letter followed by
  letters, digits, `-`, or `_`, `entry` a path inside the project, and a dependency alias may not
  be a standard library module's name or appear twice. Fix the manifest line the error names.
- **Breaking:** `doge new` refuses a name that does not start with a letter (`9lives`, `-x`).
- A pinned git dependency stays pinned until `doge update` (all, or `doge update <alias>`)
  resolves it again; deleting its `doge.lock` entry or the cache is no longer the way to pick up a
  newer commit.
- A bare `so nerd` means the built-in module even beside a `nerd.doge`; import that file with
  `so "nerd.doge" aka my_nerd`.
- Each loop pass binds its variables, and every name its body declares, afresh, so a function made
  in a loop keeps that pass's values. Every top-level `such` or `so`, even inside an `if` or loop,
  is a global every function of the file sees.
- Floats print as the shortest digits that read back as the same Float, in scientific notation
  outside `1e-4` to `1e16`. `float()` of a Str past the largest Float is `inf`, and `"inf"` and
  `"nan"` read as those values; a Float literal past it is a compile error.
- A Decimal prints in doge's own notation: a zero keeps its scale (`dec("0.00")` shows `0.00`),
  and far from 1 it uses a Float's style (`dec("0.0000001")` shows `1e-7`). `json.emit` writes
  the same digits.
- A runtime message names an object's class (`cannot take the len of a Shibe`), quotes text as a
  Doge Str literal, shows an Int past 40 digits by its ends and length, and uses plainer words.
- File, socket, and HTTP failures say what went wrong in plain words with a fix, never the
  operating system's or a library's text: a host that does not resolve, a directory where a file
  was expected, text that is not UTF-8 (naming the first bad byte).
- `fetch.write` and `fetch.write_bytes` replace a file atomically, and `fetch.list` raises an
  `IOError` naming an entry whose name is not UTF-8.
- HTTP redirects follow the Fetch standard: up to 20, a 307 or 308 repeats the method and body,
  a 303 (or a 301 or 302 answering a POST) becomes a GET, and a redirect to another origin drops
  `Authorization`, `Cookie`, and `Proxy-Authorization`. Requests send `User-Agent:
  doge/<version>` and header names in lower case, an `http://` request through a proxy uses a
  `CONNECT` tunnel, and a response header outside ASCII keeps its text.
- `hunt` names a bad pattern's problem and position, rejects a replacement that names a group the
  pattern lacks, and compiles each pattern once.
- `roll` seeds itself from the operating system's random source, and `roll.int` takes bounds of
  any size.
- `chase.run` reports a program killed by a signal as minus the signal number (`-9`).
- `pack.zoom` copies only the globals the pup's code can reach; one that cannot be copied is a
  catchable error naming it.
- Output to a file or pipe is buffered, and written out before every wait and at a line end once
  a tenth of a second has passed, so a program stopped by Ctrl-C keeps what it printed.
- Faster programs: Strs append in place, Str indexing takes constant time even with non-ASCII
  text, Str literals and big Int literals are built once, and the interpreter behind `doge repl`
  and `doge test` finds names in precomputed slots (calls take about half the time). A large
  program builds on every core (a 6,700-line project in about 9 s instead of 25 s on 12 cores).
- A built binary contains none of your comments and no directory of the machine that built it;
  error reports name a project's file by its path inside the project. Script builds pass doge's
  own rustflags plus your `RUSTFLAGS`, so rustflags set in a cargo config file no longer apply.
- Generated programs build against the dependency versions doge was tested with, and the build
  cache is keyed on the generated Rust, so a doge upgrade always rebuilds.
- Colour stays off with `CLICOLOR=0` or `TERM=dumb`, and `CLICOLOR_FORCE` forces it, in `doge`
  and in built binaries alike. Reports on stderr are separated by one blank line.
- The REPL echoes a value in literal form (a Str shows quoted), names the entry an error comes
  from (`<repl-3>:2`), and runs piped input without the banner or prompts, exiting 1 when any
  entry failed.
- Outside a UTF-8 terminal, `doge test` marks results `ok`/`FAILED` instead of `✓`/`✗`.
- `doge fmt` keeps a file's CRLF line endings, replaces a file through a temporary file keeping
  its permissions, and refuses a file you may not write.
- Warnings in a git dependency's files are not shown and do not fail
  `doge check --deny-warnings`; its errors still show.
- `doge lsp` exits 1 when `exit` comes without `shutdown`, and exits when its client closes stdin.
- A doge bug report, from a panic or a generated program that failed to build, exits 101 and
  names the doge version and platform.
- Library crates (`doge-runtime`, `doge-compiler`, `doge-interp`, `doge-lsp`) are internal parts
  of the `doge` CLI with no stable API.

### Deprecated

- The `strings` module: each call warns (`W0602`) with the call rewritten as a method, which
  editors apply as a quick fix: `s.upper()`/`s.lower()` for `strings.beeg`/`smoll`, `s.trim()`,
  `s.split(sep)`, `parts.join(sep)`, `sub in s` for `strings.contains`, `s.index_of(sub)` (which
  gives `none`, not `-1`) for `strings.index`, and `s.replace(old, new)`. It goes away in the
  next release.
- `nerd.min(a, b)` and `nerd.max(a, b)`: each call warns (`W0602`) with the rewrite to the builtin
  `min([a, b])` / `max([a, b])`.
- `Dict.remove(key)`: the first call in a run warns on stderr (`W0801`). Write `d.pop(key)`,
  which removes the key and returns its value the same way.

### Removed

- **Breaking:** `Bytes.find`: use `b.index_of(needle, start)`, which gives `none` instead of `-1`
  when the needle is absent.

### Fixed

- A runtime error after a call returned reported the called function's line (and, after a module
  call, the module's file) instead of its own, both uncaught and in `err.line`/`err.file`; under
  `doge test`, an error raised in an imported module reports the module's line.
- The interpreter behind `doge repl` evaluates an assignment's target before its value, as a built
  program does: the object and index of `xs[i] = f()`, and the current value of `x += f()`, before
  `f()`.
- A nested function that calls itself no longer leaks memory when the function defining it runs
  in a loop, and the interpreter runs the right body for nested functions that share a name
  (#87).
- A global that nothing has set yet stays unset in a `pack.zoom` pup instead of arriving as
  `none`, and a pup under `doge test` or the REPL no longer re-runs module initializers.
- Assigning to a builtin's name that no `such` declared (`len = 5`) is a compile error instead of
  a doge bug report.
- An escape inside a string nested two or more `{…}` holes deep (`"{"{"q\"q"}"}"`) lexes, and a
  `while` followed by `else` says loops have no `else`.
- A long chain of operators or calls, and a long List, Dict, or argument list, builds in time
  proportional to its length (a 1000-term sum took about four minutes), and `doge check` is linear
  in the number of bindings in a scope.
- `howl.recv` respects `max_bytes` for text it already buffered, a DSON number with a very long
  exponent reads as infinity or zero, `dson.emit(-0.0)` keeps the sign, and repeating an empty Str
  or List by a huge count returns at once.
- `List.pop` and `List.insert` with an index past every machine Int raise `IndexOutOfBounds`, and
  `bytes([256])` says `from 0 to 255`.
- `gib()` in the REPL no longer hangs, a blank line inside a pasted function no longer cuts it
  short, and a line at the left edge after a finished block is an entry of its own.
- A script whose stderr is a pipe nobody reads exits with status 1 on an uncaught error instead of
  crashing while writing it.
- A panic anywhere in `doge` or a program it built is reported as a doge bug, never as raw Rust.
- `doge build` refuses to write the binary over a file of the program (a script named `hi`) instead
  of destroying the source, and `doge build -` names the binary `doge_program`.
- A relative `DOGE_CACHE_DIR` is taken from the current directory; before, every build after the
  first failed. `doge.lock` values with quotes or backslashes are written escaped.
- A missing project entry is reported at the `entry` line of `doge.toml`.
- `doge new --help` prints help instead of creating a directory named `--help`, and a directory
  given as a script is reported as one instead of as a missing file.
- `doge test` warns about a `test` function with parameters instead of skipping it silently, never
  follows a symbolic link to a directory, and skips hidden directories and `target/`.
- `doge fmt` keeps an own-line comment inside brackets at the indentation of the lines around it.
- The language server shows a diagnostic on the file it is in and clears it once fixed, resolves
  git dependencies from `doge.lock` and the cache (fetching a missing one in the background)
  instead of reporting each as not fetched, completes user modules and their members, places
  columns right after emoji, and answers a malformed request with `InvalidParams` instead of
  stopping.
- Every crate on crates.io carries the Apache-2.0 license text and no longer ships agent
  instruction files, and the README there shows its banner and working links.

### Security

- Updated `rustls`, `rustls-webpki`, `webpki-roots`, and `url` past RUSTSEC-2026-0285,
  RUSTSEC-2026-0346, RUSTSEC-2026-0348, RUSTSEC-2026-0349, RUSTSEC-2026-0381, RUSTSEC-2026-0382,
  and RUSTSEC-2026-0592 (TLS handshake and certificate checks used by `howl`).

[Unreleased]: https://github.com/DogeLanguage/doge/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/DogeLanguage/doge/compare/v0.3.6...v0.4.0
