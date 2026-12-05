# Changelog

All notable changes to Doge are recorded here. The format follows
[Keep a Changelog 1.1](https://keepachangelog.com/en/1.1.0/), and Doge uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0 a minor release may break
programs; every such change is marked **Breaking** with what to do instead. Releases up to 0.3.6
are described on the [GitHub releases page](https://github.com/DogeLanguage/doge/releases).

## [Unreleased]

### Added

- Import aliases: `so nerd aka n` and `so "lib/shibe-math.doge" aka shibe` bind only the alias
  (`aka` is a new keyword). A file imports each module once (E0614), an alias may not take a
  built-in module's name (E0613), and a path import whose stem is not a plain name, or is a
  built-in module's, names the module with `aka`.
- Class constants, `so NAME = value` in a class body: read as `Point.NAME`, `self.NAME`, or
  `shapes.Square.NAME`, inherited and redefinable by a subclass, bound where the class is defined.
  `Point.NOPE` is E0514, assigning one through `self` or the class is E0513, and through another
  object a catchable `AttrError`.
- The display hook `show` and the equality hook `equals`: a class's `such show:` decides how
  `bark`, `str()`, interpolation, collections, the REPL, and a raised error show it; `such equals
  much other:` decides `==`, `!=`, and List `in`, `count`, `index_of`, and `remove`. Wrong hook
  parameters are E0511/E0512; a hook returning the wrong type is a catchable `TypeError`.
- A class body may be empty (`many Timeout much NetError:` then `wow`), a parent may be a class of
  an imported module (`many Square much shapes.Shape:`), and `super` works inside a function,
  lambda, or comprehension written in a method.
- Keyword arguments on every call: methods (`shibe.greet(times = 2)`), `super.init(name, mood =
  "sleepy")`, lambdas, nested functions, function values passed around, bound methods, and after
  `many` spreads (`add3(many xs, c = 3)`). A call through a value binds them when it runs; a
  keyword that names no parameter, fills one twice, or names a required builtin parameter is a
  catchable `TypeError` there, worded as the compile-time error, with the call shape as its hint.
- Collection methods and stdlib functions take their optional parameters by name:
  `xs.sort(key, reverse = true)`, `s.pad_start(8, fill = "0")`, `xs.index_of(x, start = 2)`,
  `d.get(k, default = 0)`, `xs.pop(index = 0)`, `nerd.round(x, digits = 2)`. Required ones stay
  positional.
- Raw strings `r"…"` (no escapes, no holes: `hunt.find(r"\d{3}", s)`), multiline strings
  `"""…"""` and `r"""…"""` whose closing `"""` sets the indentation every line loses, and format
  specs in interpolation holes: `"{price:,.2f}"`, `"{n:>6}"`, `"{x:08x}"`, `"{share:.1%}"` (fill,
  align, sign, `0`, width, `,`/`_` grouping, precision, and the types `f e % x X o b`). A spec's
  shape is checked at compile time (`E0117`–`E0121`); a spec the value cannot take is a catchable
  `TypeError`. Multiline mistakes are `E0115` and `E0116`.
- `anyway`, a cleanup block after `pls` (and its `oh no`): it runs once on every way out, a caught
  or uncaught error, `return`, `bork`, or `continue` included, then the pending outcome resumes. A
  bare `oh no!` catches without binding a name.
- Error classes. `Error` is a built-in class and every runtime error kind (`KeyError`, `ValueError`,
  …) is a built-in class inheriting it, so `many DogMissing much Error:` (or `much KeyError`) makes
  your own, `bonk DogMissing("walter")` raises it, and `oh no err!` binds that same object with its
  fields; `isa(err, KeyError)` catches a whole family. Every error has a read-only `err.hint`, the
  `such fix:` text or `none` (GitHub issue #83).
- `bonk` of a class name is a compile error (E0509), assigning `self.type`, `self.message`,
  `self.file`, `self.line`, or `self.hint` in an error class is one too (E0510), and `bonk` of an
  object whose class does not inherit `Error` warns that it raises a plain `Bonk` (W0501), with a fix
  that makes the class an `Error`.
- `NameError`, a catchable runtime error kind: a function, method, or module reading a global
  before the top-level line that sets it has run (`doge has not set later yet`).
- Warning W0303 (`very shadow. much builtin.`) for a binding that takes a builtin's name.
- Every compile error in one run: the lexer, parser, and checker recover after an error, so
  `doge check`, `bark`, `build`, `test`, the REPL, and the language server report every problem in
  file and position order (one per statement, nothing from a block whose header is broken). A text
  report stops after 20 errors with a note counting the rest; `--format json` lists them all.
- Warnings (`W` codes) for code that can never run, an unused import, and an unused local variable;
  they print to stderr and never fail a run. `doge check --deny-warnings` fails on one. Editors
  show them as warnings and fade the unused or unreachable code.
- "Did you mean" hints for misspelt names, builtins, module members, `super` methods, parents, and
  keywords, and doge spellings for another language's syntax (`print(x)`, `&&`, `else if`, `x++`,
  `null`, `try:`, `function f(x):`, `=` in a condition, a trailing `;`, …). A fix that is one edit
  is shown as the corrected line and carried in the JSON output as a `suggestion`.
- An unknown name used before its declaration, or declared in another function, points at that
  declaration instead of suggesting to declare it.
- `doge repl` is a full line editor: arrow keys, Emacs keys, `Ctrl-R` search, Tab completion
  (keywords, builtins, stdlib members, the session's names, module members), and history kept
  across sessions (1000 entries, in the platform's state directory; `DOGE_HISTORY` overrides).
- REPL commands `:help`, `:load <file>`, `:reload`, `:reset`, `:quit`; `exit`, `quit`, or `help`
  typed alone says which command to use.
- The REPL imports your own modules (`so helper`, a project dependency, or a path), once per
  session, and runs `pack.zoom`.
- Ctrl-C while a REPL snippet runs stops it and keeps the session; `pls` cannot catch it. A
  snippet waiting in `nap.rest`, `pack.fetch`, `pack.sniff`, a `howl` socket, or `chase.run` (whose
  command is ended) stops within a moment, and so do the pups the session started.
- Exponent literals: `1e300`, `2.5e-3`, `1E5` and `6.02e+23` are Floats.
- A Float literal past the largest Float is a compile error (`very float. much big.`), reported by
  `doge check`, the language server and the REPL; the hint names `dec("...")` for exact values.
- `doge` refuses a Rust toolchain older than it needs before building (`very rust. much old.`,
  naming both versions) instead of reporting a doge bug.
- Prebuilt `doge` binaries for Linux on x86_64 and aarch64 (static musl builds, plus x86_64 glibc),
  macOS on Apple silicon and Intel, and Windows on x86_64. Each release ships `SHA256SUMS` and
  GitHub build provenance attestations, each archive carries `LICENSE` and
  `THIRD-PARTY-LICENSES`, and each binary embeds its dependency list for `cargo audit bin`.
  `cargo binstall dogelang` installs them.
- A crash report names the doge version and platform on its first log line.
- `SECURITY.md` with private vulnerability reporting, `CONTRIBUTING.md`, a code of conduct, and
  issue forms.
- `doge --help`, `doge <command> --help`, `doge help [command]` and `doge --version`; options
  take `--flag=value` or `--flag value`, `--` ends options, and a mistyped command or option is a
  usage error (exit 2) with a `did you mean` fix.
- `doge init` makes an existing directory a project; `doge new` and `doge init` also write a
  sample module with its test and a `README.md`, ignore the Windows `.exe` binary, and start a git
  repository when git is installed and the project is not already in one.
- `doge fmt` takes several files and directories (default: the project), formats stdin with `-`,
  and prints a unified diff with `--diff`.
- `doge test` runs every `test_*.doge` file in the project when given no path, filters tests by
  name with `--filter`, writes JUnit XML with `--junit <file>`, and shows a failure as the
  runtime error report: a caret at the failing expression and the calls that led there.
- `doge bark -` and a bare `doge` with piped stdin (`doge < script.doge`) run the script on stdin.
- `--color auto|always|never` on every command, also for a script's runtime error under
  `doge bark`.
- The language server answers hover (headers, `#` doc comments, and STDLIB.md text for builtins
  and stdlib members), go to definition, find references across the workspace, rename (keyword
  arguments and other files included, refusing builtins, stdlib members, imports, and methods),
  the document outline, and whole-document formatting.
- The language server highlights every use of the name under the cursor in the file, marking
  where it is bound or assigned as a write.
- The language server offers each diagnostic's one-edit fix as a preferred quick fix (code
  action), so an editor's light bulb or auto fix applies it. An unused import's fix removes its
  line, and `doge check --format json` carries it as the warning's `suggestion`.
- The VS Code extension is packaged and attached to each release (`doge-vscode-<version>.vsix`,
  in `SHA256SUMS` and attested), with hover, navigation, rename, outline, and formatting, a
  restart command, a `doge.trace.server` setting, install instructions when `doge` is missing,
  Workspace Trust support, and indentation-aware editing (`{}` pairs, indent after `:`, folding by
  indentation).
- The language server shows every diagnostic on the file it is in, clears it once fixed, and
  checks the open files importing a module again when it changes. It negotiates UTF-8 positions
  and syncs edits incrementally.
- An uncaught runtime error names its type, points a caret at the expression that failed with its
  `file:line:column`, lists the calls that led there (most recent first, recursion collapsed), and
  ends with a `such fix:` hint where one exists. It is coloured like a compile error on a terminal
  (`NO_COLOR` turns it off), and both engines print the same bytes.
- `doge check` takes any number of scripts and directories (searched for `*.doge` as `doge fmt`
  searches them) and reports every diagnostic of every file once, even from a module several
  checked scripts import; `--format json` covers them all (#86).
- `doge fmt` and `doge check` warn on stderr about a directory given that holds no `.doge` file,
  naming it, and still exit 0.
- Str methods for text: `split()` on whitespace and `split(sep)`, `lines()`, `trim()`,
  `trim_start()`, `trim_end()`, `starts_with(prefix)` and `ends_with(suffix)` (#82),
  `index_of(sub, start)`, `count(sub)`, `replace(old, new)`, `upper()`, `lower()`,
  `pad_start`/`pad_end`/`center(width, fill)`, `code()`, and `is_digit()`, `is_alpha()`,
  `is_alnum()`, `is_space()`, `is_upper()`, `is_lower()`. `parts.join(sep)` joins a List of Strs,
  and the `char(n)` builtin turns a code point into its one-character Str.
- `List.index_of` and `Bytes.index_of` take an optional `start`; a negative one counts from the end.
- A Set type: `{1, 2}` literals, `set()` and `set(items)`, the methods `add`, `remove`, `clear`,
  `copy`, and `is_subset`, and the operators `|`, `&`, `-`, and `^` (union, intersection,
  difference, symmetric difference). A Set is insertion-ordered, its `==` ignores order, and a Set
  literal of literals may be a parameter default. Mixing `key: value` and bare items in one `{…}`
  is the compile error E0214.
- Dict keys may be an Int, Bool, or `none` as well as a Str (`{1: "one", true: "yes"}`). Any other
  key is a catchable `TypeError` wherever it is used; `json.emit` and `dson.emit` refuse a Dict with
  a non-Str key and a Set, with a hint.
- `Dict.get(key, default)`, `Dict.pop(key)` / `pop(key, default)`, `Dict.copy()`, and
  `Dict.update(other)`; `List.pop(i)`, `List.extend(items)`, `List.copy()`, and `List.count(x)`.
- `List.sort(key, reverse)`: a `true` `reverse` sorts descending and keeps equal elements in their
  original order.
- `<`, `<=`, `>`, and `>=` compare two Lists in the order `sort` gives them (`[1, 2] < [1, 3]`).
- `type(x)` names a value's type as a Str (`"Int"`, `"Range"`, an object's class name), and
  `isa(x, Class)` tests whether `x` is an object of `Class` or of a class inheriting from it (#84).
  A literal or a function's name as `isa`'s class is a compile error (`E0409`).
- Builtins `sorted(items, key, reverse)`, `sum(items)`, `min(items, key)`, `max(items, key)`,
  `enumerate(items, start)`, `zip(xs, ys, …)` (stopping at the shortest), and `list(items)`, each
  taking anything a `for` loop walks. A builtin's optional parameters take keyword arguments,
  checked at compile time: `sorted(xs, reverse = true)`, `enumerate(xs, start = 1)`.
- `range(a, b, step)`, counting by `step`, down when it is negative.
- `nerd.round(x, digits)` rounds to that many places and keeps `x`'s type; a Float rounds the
  digits `bark` shows (`nerd.round(2.675, 2)` is `2.68`), and negative `digits` round left of the
  point.
- `env.exit(code)` ends the program with an exit code, `env.whine(x)` writes a line to stderr, and
  `env.slurp()` reads all remaining standard input. Under `doge test`, a test that calls
  `env.exit` fails (`very exit. much early.`) and the run goes on.
- `int(text, base)` reads digits in base 2 to 36 (`int("ff", 16)`, also `base = 16`); text with a
  `0x`, `0o`, or `0b` prefix is a `ValueError` whose hint drops the prefix.
- Lambdas: `much x, y: x + y` (or `much: 42`) is a function value whose body is one expression,
  with a function header's defaults and `many rest`. It captures like a nested function and
  prints as `<function much (line 4)>`. A statement as its body is E0215, a missing `:` E0216.
- Comprehensions: `[x * 2 for x in xs if x > 0]`, `{k: v for k, v in d.items()}`, and
  `{len(w) for w in words}` build a List, Dict, or Set from any number of `for` clauses and `if`
  filters. Their variables live only inside them and are bound afresh for each item. A filter
  before the first `for` is E0217; an unused comprehension variable is warning W0302.
- Spread at a call site: `f(1, many xs)` passes a List's items as separate arguments, for every
  kind of call, `super` included. A non-List is a catchable `TypeError`; the count is checked when
  the call runs. `many` outside a call's arguments is E0218.
- A tutorial (`docs/TUTORIAL.md`) that builds a small tested project step by step, how-to
  recipes (`docs/HOWTO.md`) for common tasks, and a commented `examples/tour.doge` that shows
  the whole language in one program.

### Changed

- **Breaking:** an Error class may no longer declare a constant or method named `type`,
  `message`, `file`, `line`, or `hint` (E0510): `err.hint` always read doge's own attribute and
  never reached it. Rename it (`so KIND = …`).
- **Breaking:** a Decimal and a Float compare exactly, as an Int and a Float already did:
  `dec("0.1") == 0.1` is now `false` (the Float is a hair above one tenth) and
  `dec("1e400") == float("inf")` is `false`. To compare in one type, convert first
  (`dec(0.1) == dec("0.1")`). Since the order is now exact, `sorted`, `List.sort`, `min`,
  `max`, and List `<` accept Decimals beside Floats instead of raising a `TypeError`.
- **Breaking:** `aka` is a reserved word; rename a variable or function called `aka`. A method
  named `show` with parameters, or `equals` without exactly one, no longer compiles, and a `show`
  that prints instead of returning its text makes `bark obj` a `TypeError`: rename the method or
  make it return the text. `Class.name` that names no class constant is now a compile error
  (E0514) instead of a run-time one.
- A bare `so nerd` means the built-in module even beside a `nerd.doge` (import that file with
  `so "nerd.doge" aka my_nerd`), and a binding named like a built-in class (`KeyError`, `Error`, …)
  shadows it in its scope with warning W0303 instead of being an error (E0302).
- `pack.sniff`'s optional parameter is named `secs`, as in `howl` and `nap`.
- E0408 (`very keyword. much dynamic.`) is retired: doge does not raise it.
- **Breaking:** `anyway` is a keyword: rename a variable, function, or field called `anyway`.
- **Breaking:** a caught error is an object of its error class: `type(err)` is its class name
  (`"KeyError"`) instead of `"Error"`, two errors are equal only when they are the same object, and
  inside a List or Dict an error shows as `<KeyError: message>`. Compare `err.type` or use
  `isa(err, KeyError)` instead of comparing errors.
- **Breaking:** `Error` and the error kind names are built-in classes: rename a top-level function,
  class, or variable that uses one (E0302).
- A runtime message that describes an object names its class (`cannot take the len of a Shibe`)
  instead of `an Object`.
- Calling a user module's constant (`utils.TRIPLE(5)`) calls it through its value when the
  constant may hold a function, such as a `much` function; a constant whose value is a literal, a
  comprehension, or an operator's result is still a compile error (E0612).
- **Breaking:** `range(...)` is a lazy Range, not a List: its Ints are made as they are walked, so
  `range(0, 2**62)` no longer raises. `for` loops, `len`, `in`, indexing, and slicing work as
  before, but `bark range(3)` prints `range(0, 3)`, `range(3) == [0, 1, 2]` is `false`, a Range
  has no List methods, and `json.emit` refuses one. Write `list(range(n))` where a List is needed.
- **Breaking:** a variable read where some path has not set it is a compile error (E0311,
  `very unset. much maybe.`) instead of reading `none`: set only inside an `if`, a loop that may run
  zero times, or a `pls` that may fail first. Declare it before the block (`such found = none`) and
  assign it inside. A nested function counts as reading what it captures wherever it is used.
- **Breaking:** a second `such` of a name its scope may already hold is an error (E0302) instead of
  a reassignment; drop `such` to reassign. Declaring it on separate branches stays fine.
- **Breaking:** a loop variable or a caught error's name exists only inside its loop or handler,
  and may not reuse a variable, parameter, constant, or function name of its scope or the variable
  of a loop around it (E0302). Read a value after the loop through a variable declared before it.
- **Breaking:** a binding with a builtin's name means that binding in its whole scope: after a
  top-level `such len = 3`, `len` is the variable in every function of the file, and calling it
  fails. Functions and objects may now take a builtin's name too. Each such binding warns (W0303).
- **Breaking:** a `so` constant cannot be bound again in its scope by `so`, `such`, a loop variable,
  a caught error's name, or unpacking (E0304). A function may now use the name for a parameter or a
  local of its own.
- Each loop pass binds its variables, and every name its body declares, afresh, so a function made
  in a loop keeps that pass's values (it used to see the last pass's).
- Every top-level `such` or `so`, even one inside an `if` or loop, is a global every function of the
  file sees.
- **Breaking:** `List.index_of` gives `none` when the item is absent instead of raising a
  `ValueError`, matching every other search: test the result with `== none` instead of wrapping
  the call in `pls`/`oh no`.
- **Breaking:** `x in d` on a Dict with an `x` that cannot be a key (a Float, a List, …) is a
  catchable `TypeError` instead of `false`; test with a key type, or convert first with `int(x)` or
  `str(x)`.
- The interpreter behind `doge repl`, `doge test`, and `DOGE_INTERP=1` finds every name in a
  numbered slot worked out before the program runs, instead of a table of names built on every
  call: function and method calls take about half the time, and loops about a quarter less.
- **Breaking:** a decimal Int with a leading zero (`010`) is a compile error naming both readings;
  write `0o10` or `10`. A number glued to a keyword (`1if`) is an error too; put a space between.
- The front-end API returns every diagnostic: `parse`, `load`, and `format` fail with
  `Diagnostics`, and `check`, `check_program`, and `check_snippet` return them (errors and warnings).
- **Breaking:** a Str inside a List or Dict now prints as an escaped literal: `bark ["a\"b"]`
  prints `["a\"b"]`, where it printed `["a"b"]`, and `{`, `\`, and control characters are
  escaped too. This changes `bark`, `str()`, and interpolation of collections on both engines;
  print the items themselves to get their raw text.
- The REPL echoes a value in literal form, so a Str result shows quoted and escaped (`"ab"`).
- Piped into `doge repl`, input runs without the banner or prompts, a construct still open at the
  end still runs, and the exit status is 1 when any entry failed.
- REPL errors name the entry they come from (`<repl-3>:2`), so an error in a function entered
  earlier shows that function's line.
- **Breaking:** an Int or Decimal result larger than 32 MiB (about 80 million digits) raises a
  catchable `Overflow` instead of exhausting memory. Keep huge numbers below that size.
- **Breaking:** math that mixes an Int with a Float stays exact or raises a catchable `Overflow`;
  it never turns a huge Int into infinity. `Int / Int` divides exactly and rounds once, so
  `10 ** 400 / 10 ** 399` is `10.0`. `float()` and `nerd` functions given an Int or Decimal past
  the Float range raise `Overflow`.
- **Breaking:** NaN follows IEEE 754: `<`, `<=`, `>` and `>=` with a NaN are `false` instead of a
  `TypeError`, sorting puts NaN after every other number, and `nerd.min`/`nerd.max` return the
  NaN. `int()` of NaN is a `ValueError` and of infinity an `Overflow`.
- **Breaking:** `nap.parse` reads only the documented fixed layout and rejects dates that do not
  exist (`2024-02-31`). `nap.stamp` raises a `ValueError` for a year outside 0000 to 9999, so every
  stamp reads back with `nap.parse`.
- **Breaking:** `crypto.token` accepts at most 1 MiB per call; a larger size is a `ValueError`.
  `range` and `crypto.token` sizes too large to allocate raise `Overflow`.
- **Breaking:** `doge check`, the language server and the REPL report every call error a build
  reports (argument counts, keyword arguments, module members, `super`, nested imports and
  objects, assigning to a function, object or module), so they reject programs they used to
  accept. The argument-count message uses one wording everywhere.
- **Breaking:** two bound methods are equal only when bound to the very same List or Dict, not to
  an equal one.
- Floats print as the shortest digits that read back as the same Float, in scientific notation
  outside `1e-4` to `1e16` (`1e300`, `-2.5e-7`).
- `float()` of a Str past the largest Float is `inf`, and `"inf"` and `"nan"` read as those values.
- A malformed `howl` URL is a `ValueError`; HTTP failures are described in plain words.
- An Int longer than 40 digits in an error message shows its first and last ten digits and its
  digit count; `bark` and `str()` still print it in full.
- Runtime messages use plainer wording and no dashes.
- Generated programs build against the dependency versions doge was tested with.
- The minimum supported Rust is 1.86.
- The prebuilt `doge` binaries are built with integer overflow checks on. A `cargo install`
  build keeps Cargo's default (off); programs behave the same under both.
- Library crates (`doge-runtime`, `doge-compiler`, `doge-interp`, `doge-lsp`) are internal parts
  of the `doge` CLI with no stable API. `doge_interp::run_program` is replaced by `Interp::run`,
  and `Diagnostic.headline` is a `&'static str`. `Interp::error_site` is replaced by
  `DogeError::trace` and `Interp::sources`.
- **Breaking:** `doge check` prints nothing for a clean script instead of its syntax tree. Rely
  on the exit status; `doge check --ast` still prints the tree for debugging.
- **Breaking:** `doge test` runs a test file's top-level code before its tests, so top-level
  `such` variables hold their values in tests. Move code that must not run under `doge test`
  into a function.
- **Breaking:** `doge test` captures what a test prints and shows it only when that test fails;
  pass `--nocapture` to see all output. Outside a UTF-8 terminal it marks results `ok`/`FAILED`
  instead of `✓`/`✗`.
- **Breaking:** a bare `doge` with stdin that is not a terminal runs stdin as a script instead of
  starting the REPL. Run `doge repl` to drive the REPL from a pipe.
- **Breaking:** `doge new` refuses a name that does not start with a letter (`9lives`, `-x`).
- `doge fmt` replaces a file through a temporary file and a rename, keeping its permissions.
- `doge check --format json` also prints problems in `doge.toml`, `doge.lock`, and dependencies
  as JSON.
- Colour also stays off when `CLICOLOR=0` or `TERM=dumb` is set (a `CLICOLOR_FORCE` other than
  `0` still forces it, and `--color always|never` still wins), in `doge` and in built binaries
  alike.
- Warnings in a git dependency's files (and its own path dependencies) are not shown and do not
  fail `doge check --deny-warnings`, as cargo caps a non-local dependency's lints; its errors still
  show, and path dependencies keep their warnings.
- Reports on stderr are separated by one blank line, as rustc separates diagnostics: a warning
  followed by a runtime error, one file's diagnostics followed by the next file's, a usage or file
  problem followed by another.
- **Breaking:** a runtime error's `err.message` no longer contains the fix (`; use
  fetch.read_bytes for binary data`, `; make the Float a Decimal with dec() …`); it states only
  what went wrong, and the fix shows as `such fix:` when the error goes uncaught. Code that matched
  the old message text must drop the fix part.
- A large program builds on every core: each function, object, and closure is generated as a
  unit rustc optimizes in parallel. A 6,700-line project builds in about 9 s instead of 25 s on
  12 cores (14 s on 4).
- A compiled program builds each Str literal, and each Int literal too large for 64 bits, once
  instead of at every evaluation, so a loop that uses Str literals as Dict keys, in comparisons,
  or in appends runs up to about twice as fast.
- The interpreter behind `doge repl` and `doge test` also builds each Str literal and big Int
  literal once instead of at every evaluation; `bench/literals.doge` runs about 20% faster on it.
- A built binary no longer contains your comments or any directory of the machine that built
  it: it embeds only the code of each source line its error reports show, and the build remaps
  the cargo home, Rust toolchain, doge cache, and runtime source paths rustc would embed. Runtime
  error reports and `err.file` name a project's file by its path inside the project (a
  dependency's under `<name>-<version>/`) and a script outside any project as it was given, in
  both engines; a report's source line shows without its comment. Script builds pass doge's own
  rustflags plus your `RUSTFLAGS`, so rustflags set in a cargo config file no longer apply.
- `docs/GRAMMAR.md` is the complete grammar in ISO EBNF, with a lexical section (source text,
  comments, indentation, identifiers, number and string literals and the forms rejected), and
  a guard keeps every rule defined and reachable. `docs/SYNTAX.md` gains §3.1, equality and
  ordering (Int, Float, and Decimal mixing, NaN, collections, the `equals` hook, and how `<`
  differs from sort order), and every catchable error in the docs names its kind.
- The VS Code extension's version follows the doge release it ships with, so each release
  attaches `doge-vscode-X.Y.Z.vsix` under the doge version (the extension was 0.3.0).
- `cargo binstall dogelang` on Linux installs the static musl build, which runs on every
  distribution. The x86_64 glibc archive is built on Ubuntu 22.04 and needs glibc 2.35 or newer
  (was 2.39).
- **Breaking:** `x.name(args)` calls what reading `x.name` gives: a field holding a function
  (`self.cb = much n: n + 1`, then `s.cb(1)`) or a class constant read through an object
  (`self.MAKE(3)`) is called through its value, before the method of that name. Before, such a
  call was an `AttrError`, and a field named like a method was skipped. Rename a field that
  shares a method's name to keep calling the method.
- **Breaking:** `doge.toml` refuses a dependency alias that is a standard library module's name
  (it could never be imported: the module wins) and an `entry` outside the project (absolute or
  with `..`). Rename the alias, and keep the entry inside the project.
- `doge fmt` keeps a file's CRLF line endings (rustfmt's `Auto` style) and refuses a file you
  may not write instead of replacing it.
- `doge lsp` exits 1 when `exit` comes without `shutdown`, as the protocol asks, and exits when
  its client closes stdin instead of running on.
- `-h`/`--help` wins over any mistake among a command's options (`doge check --bogus --help`
  prints help), and an empty option value (`--target ''`) is a usage error.
- `doge build -` names the binary `doge_program`, not `<stdin>`.
- A doge bug report from a generated program that failed to build exits 101, as a panic does.
- An unknown name that is a standard library module (`nerd.sqrt(4)` without `so nerd`) suggests
  the import, as a fix editors can apply.

### Deprecated

- `nerd.min(a, b)` and `nerd.max(a, b)`: each call warns (`W0602`) with the call rewritten as the
  builtin `min([a, b])` / `max([a, b])`, which editors apply as a quick fix. The builtins order a
  NaN as sorting does (after every other number) rather than returning it whenever it appears.

- The `strings` module: each call warns (`W0602`, `very old. much deprecated.`) with the call
  rewritten as a method, which `doge check` shows and editors apply as a quick fix. Write
  `s.upper()`/`s.lower()` for `strings.beeg`/`smoll`, `s.trim()`, `s.split(sep)`,
  `parts.join(sep)`, `sub in s` for `strings.contains`, `s.index_of(sub)` (which gives `none`, not
  `-1`) for `strings.index`, and `s.replace(old, new)`. The module goes away in the next release.
- `Dict.remove(key)`: the first call in a run warns on stderr (`W0801`,
  `very old. much deprecated.`). Write `d.pop(key)`, which removes the key and returns its value
  the same way.

### Removed

- **Breaking:** `Bytes.find`: use `b.index_of(needle, start)`, which gives `none` instead of `-1`
  when the needle is absent.

### Fixed

- The `show` hook now decides every place a value is shown: `bonk` of a List or Dict holding
  objects (`bonk [P()]` was `[<P>]`), `env.whine`, and an Error joined to a Str with `+` or `+=`
  (`"caught: " + err` now reads as `"caught: {err}"`).
- A Decimal prints in Doge's own notation, never the library's: a zero keeps its scale
  (`dec("0.00")` shows `0.00`, was `0`), and scientific notation, used only far from 1, has
  a Float's style (`dec("0.0000001")` shows `1e-7`, was `1E-7`; `dec("1.5e30")` shows
  `1.5e30`, was `15e+29`). `json.emit` writes the same digits.
- The `%`, `f`, and `e` formats of a zero no longer grow zeros before the point: `"{0.0:%}"`
  is `0%` (was `000%`) and `"{dec("0e3"):f}"` is `0` (was `0000`).
- A top-level variable used as an operator's left operand inside a function, when the right
  operand interpolated or compared values in a program with a `show` or `equals` hook, made the
  build fail with a compiler bug; it runs now.
- REPL: a line at the left edge after a finished `if`/`for`/`while`/`pls` block runs the block
  and is an entry of its own (it used to join the block until a blank line, losing its echo), a
  multi-line bracket or `"""` string runs as soon as it closes, and piped input reads in linear
  time (a 4000-line function took 20 s).
- REPL: redefining a class no longer changes the constants that the old class's instances,
  subclasses, and pups read; a loop variable or caught error name no longer reappears in later
  entries; a `so` inside a block is a constant too, and a constant redeclared with `such`, a
  function, or a class is no longer one; a class from a failed entry whose constants never ran
  is forgotten instead of raising `NameError` forever.
- REPL: `exit()`, `quit()`, and `help()` print how to leave or get help, and a mistyped `:`
  command suggests the closest one.
- `doge test` says "the only test was left out" for a single filtered test, warns about a
  `test` function with parameters instead of skipping it silently, and shows files from a
  project subdirectory through `..` instead of as absolute paths.
- `doge build` refuses to write the binary over a file of the program (`doge build -o s.doge
  s.doge`, or `doge build hi` for a script named `hi`) instead of destroying the source.
- A relative `DOGE_CACHE_DIR` is taken from the current directory; before, every build after the
  first compile failed.
- File-system failures in `doge build`, `fmt`, `new`, `test --junit`, `cache`, and dependency
  fetches name the cause in plain words with a fix, never raw OS error text.
- A missing project entry is reported at the `entry` line of `doge.toml`, with a fix there.
- Language server: renaming to a built-in class name (`Error`) is refused, as a builtin's name is.
- Language server completion offers the user modules and dependencies a file can import (after
  `so `) and their members (after `helper.` and `helper.Point.`), and no longer offers a loop
  variable or a caught error's name outside its block. Hover, go to definition, and references
  work through `module.Class.CONST`.
- `doge init <dir>` says to `cd <dir>` first; `doge cache` with no action lists `clean` and `dir`;
  `doge update` outside a project says to cd into one.
- JUnit: a test file that does not compile reports `time="0.000"`, not `-0.000`.
- In the REPL, a line typed right after the `wow` that closes a function or class is an entry
  of its own and its value is echoed, instead of joining the definition's entry.
- `range(0, step = 2)` passed the checker and then crashed the compiler; `range` takes its
  arguments by position only, so it is a compile error (E0407).
- Ctrl-C in `doge repl` stops a pup waiting in `gib` or `env.slurp` at once, and `env.slurp()` on
  the session reads through the line editor; before, the wait went on until the line or the input
  ended.
- Ctrl-C in `doge repl` stops a snippet waiting in `howl.get`, `howl.post`, or `howl.request` at
  once; before, it stopped only when the request timed out.
- `env.exit(code)` in `doge repl` saves the session's history before ending it with that code;
  before, the history of an interactive session that exited was lost.
- The language server's rename refuses a new name that would make a use of another binding mean
  the renamed one (a parameter renamed to a global it reads), and its go to definition, references,
  highlights, and rename follow the compiler's own name resolver.
- A nested function that calls itself no longer keeps itself alive through the cell holding it, so
  calling the function that defines it in a loop no longer leaks memory.
- A global that nothing has set yet stays unset in a `pack.zoom` pup instead of arriving as `none`.
- Both engines evaluate an assignment left to right with its target first: the object and index
  of `xs[i] = f()` before `f()`, the current value of `x += f()` before `f()`, and every target of
  `a[i], b.n = pair` before `pair`. The interpreter used to run the right side first.
- `pack.zoom` copies only the top-level variables and module constants the pup's code can reach,
  so a large global it never names no longer slows each `zoom`. A reachable variable that cannot be
  copied (one holding a Pup) is a catchable error naming it, where it used to arrive as `none`.
- `doge repl`, `doge test`, and `DOGE_INTERP=1` read a variable named like a builtin as the built
  program does: `such len = 3` then `bark len` reads the builtin there too. `len -= 1` and every
  other augmented assignment update the variable in both engines, as `len += 1` already did.
- Assigning to a builtin's name that no `such` declared (`len = 5`) is a compile error
  (`very undeclared. much assign.`) instead of a doge bug report from `doge bark`.
- The language server's go to definition on a read of a builtin-named variable goes to the builtin,
  where the program reads it.
- The language server resolves a project's git dependencies as `doge build` does (`doge.lock` and
  the shared cache), fetching a missing one in the background with progress, instead of reporting
  every git dependency as not fetched.
- A malformed request to the language server gets an `InvalidParams` error, and a doge bug while
  answering one is an internal error with the bug report in the log; the server keeps running.
- Language server columns are right after emoji and other text outside the Basic Multilingual Plane.
- An escape inside a string nested two or more `{…}` holes deep (`"{"{"q\"q"}"}"`) lexes.
- A `while` followed by `else` says loops have no `else` instead of asking for a value.
- `gib()` in the REPL no longer hangs; it reads through the line editor.
- Reusing the name of a class another class inherits from no longer breaks every later REPL
  entry, and a failed entry no longer leaves the names it never reached behind as `none`.
- A blank line inside a pasted function no longer cuts it short, and code after a pasted
  script's `wow` is no longer dropped.
- A `pack.zoom` pup in `doge test` and the REPL no longer re-runs module initializers, and sees
  module state as the caller left it, as compiled programs do.
- A panic anywhere in `doge` or a program it built is reported as a doge bug, never as raw Rust.
- `howl.recv` respects `max_bytes` for text it already buffered.
- Repeating an empty Str or List by a huge count returns at once instead of hanging.
- A DSON number with a very long exponent reads as infinity or zero instead of overflowing.
- The interpreter runs the right body for nested functions that share a name.
- `doge.lock` values with quotes or backslashes are written escaped.
- The build cache is keyed on the generated Rust and its manifest, so a runtime change rebuilds.
- `doge new --help` prints help instead of creating a directory named `--help`, any other option
  is checked rather than taken as a name or path, and a directory or unreadable file given as a
  script is reported as such instead of as a missing file.
- `doge test` never follows a symbolic link to a directory and skips hidden directories and
  `target/`.
- A runtime error after a call returned reported the called function's line (and, after a module
  call, the module's file) instead of its own, both uncaught and in `err.line`/`err.file`.
- `doge test` reports an error raised inside an imported module at the module's line, not the test
  file's.
- A long chain of operators or calls (`1 + 1 + … + 1`, `b.add(x).add(y)…`, `grid[i][j]…`) and a
  long List, Dict, argument list, or interpolated Str whose items can fail build in time
  proportional to their length: a 1000-term sum took about four minutes to build, and a List of
  200 Dicts about a minute; both now take seconds.
- A script whose stderr is a pipe nobody reads exits with status 1 on an uncaught error, instead of
  crashing as a doge bug while writing the error out.
- On a terminal, the `such compile. much wait.` and `such wait.` status lines stand apart from
  the warnings printed before them with a blank line, as every other report does.
- The REPL's own reports (an unknown command, a ctrl-c that stopped a snippet, unreadable input)
  and the report of a script stopped by a signal stand apart from earlier reports with a blank
  line and colour their headline and `such fix:` label as every other report does.
- `doge repl` and `doge test` no longer list the call itself as an extra caller frame when an
  argument (or the function value) of that call fails, matching a built program.
- `doge repl` and `doge test` list the string as a caller frame when a class's `show` hook fails
  while an interpolated string renders it, matching a built program.
- The Windows `doge.exe` links its C runtime statically, so it runs without the Visual C++
  Redistributable.
- Every crate on crates.io carries the Apache-2.0 license text and no longer ships agent
  instruction files, and the VS Code extension ships the licenses of the npm packages it bundles
  (`THIRD-PARTY-LICENSES` in the extension).
- The README on crates.io shows its banner, and its links resolve.
- `docs/PACKAGING.md` says how to clear the macOS quarantine mark on a binary downloaded with a
  browser (the binaries are not notarized).
- Reassigning a top-level loop variable, loop-body `such`, or caught name that a lambda captures
  (`i = -i`, `i = f()`, `i *= 3`) no longer fails to build when the new value reads the name or
  calls a function.
- A loop variable or caught error's name that takes a builtin's name (`for max in xs:`,
  `oh no type!`) hides the builtin only inside its loop or handler: before and after the block,
  and in functions written outside it, the builtin works again. W0303 now says "in this loop" or
  "in this handler".
- A keyword call that passes enough arguments but leaves a required parameter unfilled now says
  `k is missing parameter a` (E0401 at compile time, a `TypeError` through a value) instead of
  the contradictory `k takes 1 or 2 arguments, got 1`.
- A class constant's initializer is checked like a top-level `so`: reading a name set below the
  `many` line (or an unknown name), or a constant of the same class defined below it, is a compile
  error (E0301, E0311) instead of a `NameError` on every run.
- A lambda inside a function that calls itself through the variable it is assigned to gets a
  hint to define a function instead, not "did you mean" or "declare it first".
- `many Oops much Error:` after a top-level `such Error = 5` is E0501 instead of quietly
  inheriting the built-in `Error` the warning said was shadowed.
- E0215's hint writes the function out with the `much` function's own parameters and a neutral
  name (`such action much x: … wow`, `such action: … wow`), not always `such show much x:`, which
  is the display hook's name.
- `bonk kind` where `kind` holds a class (`such kind = KeyError`) is a catchable `TypeError`
  ("bonk raises an error value, and KeyError is the class itself") instead of a `Bonk` whose
  message is `<class KeyError>`.
- A nested function that reads a local declared below it gets one E0301, not also an E0311 at
  each call for the same cause.
- A lambda written in an imported module names its file (`much (utils.doge line 1)`) in its
  display and in errors, so it is not mistaken for a lambda of the main script.
- `"{much: 1}"` reports that the `:` after a `much` function in a `{…}` hole starts a format
  spec and to parenthesise it (E0216), instead of "found the end of the script".
- A keyword error on a builtin or stdlib function called through a value hints the same call
  shape as the compile-time error (`range(n), range(a, b), or range(a, b, step)`).
- `doge check` is linear in the number of bindings in a scope: 40 000 top-level `such` lines
  took 16 s, a cost that grew with the square of the count.
- A `"""` with text after it and no closing `"""` on its line reports only E0115: its body
  lines and the closing `"""` no longer read as code and add made-up indentation and string
  errors.
- A class whose parent is not a class here (E0501) reports only that: its constants, its
  constructor, and its `super` calls no longer add made-up E0514, E0401, or E0504 errors. The
  caret sits on the parent's name, and a close name comes with a quick fix.
- Did-you-mean hints carry a quick fix (a JSON `suggestion`) and the caret sits on the word
  to change: a module member (E0611, `nerd.sqr`), a `super` method (E0505), and a keyword
  argument (E0407). Every keyword error (E0406, E0407) points at the keyword instead of the
  whole call. A `super` method with no close match lists the methods `super` reaches.
- A class constant that reads a sibling bare (`so AREA = SIDE * SIDE`) gets the quick fix
  `Box.SIDE`, and `self` outside a method says it works only inside one, instead of "declare it
  first: such self = …".
- A function that reads a top-level loop variable or caught error's name is told it exists only
  inside its loop or handler, wherever the function stands; it was told to move the use below
  the loop, or that a much function cannot call itself. A loop variable that reuses the name of
  a later variable says so, instead of calling the later one "first declared here".
- E0215 (a statement in a `much` function) names the function after the variable it is
  assigned to (`such double much x: … wow`), and `much x: return x * 2` gets the quick fix to drop
  `return`.
- Two imports bound to one alias (`so nerd aka n`, then `so fetch aka n`): E0302 points at
  the alias, and the rest of the file reads `n` as the first import, as the error says, instead of
  reporting made-up member errors against the second.
- A call with the wrong number of arguments that only fails when it runs (through a function
  value, a method, or a builtin) carries the call shape as `err.hint`, as the compile-time E0401
  does: `greet(name, mood = …)`.
- A manifest, project directory, or module doge cannot read, and REPL input it cannot read,
  are reported in plain words with a fix (`it does not exist`, `it is a directory, not a file`,
  `the data is not valid UTF-8 text`), never the operating system's text and `(os error N)`.
- `doge fmt` keeps an own-line comment inside brackets at the indentation of the lines around it,
  instead of pulling it back to the indentation of the statement.
- Common syntax slips get a fix instead of a bare "doge expected … but found": `[1 2]` (add the
  comma), `bark 1, 2` and `return 1, 2` (one value: wrap them in a List), `bark "a" "b"` (join
  with +), `bark x.`, `such = 3`, `x is none` and `x is not none` (`==`, `!=`), `lambda q: q`
  (`much q: q`), `f(*xs)` (`f(many xs)`), `f(**kw)`, and `x ? 1 : 2` (`1 if x else 2`).
- Indexing or slicing a Str that holds any non-ASCII character takes constant time instead of
  walking the text, so an index loop over 400k characters with one `é` in it runs in 0.09 s, not 30 s.
- Output to a file or pipe is written out before every wait (`nap.rest`, `chase.run`, sockets, HTTP,
  `fetch`) and at a line end once a tenth of a second has passed, so a program stopped by Ctrl-C or
  a signal keeps what it printed instead of losing up to 64 KiB of finished lines.
- `howl.connect` and `howl.listen` with a host name that does not resolve say `the host name could
  not be found`, as HTTP requests do, instead of `the operating system refused`; an I/O failure the
  operating system did not report no longer claims it refused.
- `fetch.copy` of a directory says `<path> is a directory, not a file`.
- The runtime deprecation warning (`W0801`, `Dict.remove`) points at the call under a caret, with
  its file, line, and column, also when the method is called through a bound method value.
- HTTP redirects follow the Fetch standard: up to 20, a 307 or 308 repeats the method and body, a
  303 (or a 301 or 302 answering a POST) becomes a GET, and a redirect to another origin drops
  `Authorization`, `Cookie`, and `Proxy-Authorization`. An error after a redirect names the URL
  that failed and the one asked for, the timeout covers the whole chain, and requests send
  `User-Agent: doge/<version>` instead of the HTTP library's name.
- `dson.emit(-0.0)` keeps the sign (`-0.0`), as `json.emit` does. STDLIB now says that `json.emit`
  writes a Decimal and `dson.emit` refuses one.
- `bytes([256])` says `from 0 to 255` instead of a Rust range.
- `List.pop` and `List.insert` with an index past every machine Int raise `IndexOutOfBounds`, as
  indexing does, instead of a `ValueError`; such an `index_of` start finds nothing (or, negative,
  searches from the start).
- Conversion and HTTP messages quote text as a Doge Str literal (`"a\x01"`), not in Rust's debug
  form (`"a\u{1}"`).
- `int("0xff", 16)` and `roll.int(6, 1)` state only what went wrong; the fix (`drop the 0x prefix:
  int("ff", 16)`, `swap the bounds: roll.int(1, 6)`) moved to `err.hint`.
- Zero padding in a format spec no longer applies to NaN or infinity: `"{x:08.2f}"` of NaN is
  `     NaN`.
- `gib` on a line that is not UTF-8 text names the first bad byte, as `env.slurp` does.
- An HTTP response header with bytes outside ASCII keeps its text (UTF-8 when valid, else
  Latin-1) instead of reading as `""`; a reply that is not valid HTTP (a control character in
  a header, an unknown HTTP version) is an `IOError` instead of being half-read. howl now runs
  on ureq 3 (still pure-Rust rustls with ring): request header names go out in lower case,
  and an `http://` request through a proxy uses a `CONNECT` tunnel, as `https://` always did.

### Security

- Updated `rustls`, `rustls-webpki`, `webpki-roots` and `url` past RUSTSEC-2026-0285,
  RUSTSEC-2026-0346, RUSTSEC-2026-0348, RUSTSEC-2026-0349, RUSTSEC-2026-0381, RUSTSEC-2026-0382 and
  RUSTSEC-2026-0592 (TLS handshake and certificate checks used by `howl`).

[Unreleased]: https://github.com/DogeLanguage/doge/compare/v0.3.6...HEAD
