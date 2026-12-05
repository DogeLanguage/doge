---
name: writing-doge
description: >
  Write, edit, review, or debug programs in the Doge language (`.doge` files). Doge is an
  indentation-based scripting language whose keywords come from doge-speak — `such`, `much`, `many`,
  `wow`, `bark`, `pls`/`oh no`, `bonk`, `so`. Use this skill whenever you author or modify a `.doge`
  script, add an `examples/*.doge` test, or hit a Doge syntax/runtime error — even if the request just
  says "write a Doge program" or names a `.doge` file without mentioning the syntax. An LLM's Python
  instincts get Doge wrong (there is no `def`/`class`/`print`/`try`, scripts must end in `wow`), so
  consult this skill before writing the first line rather than guessing.
---

# Writing Doge

Doge is a dynamically typed, indentation-based scripting language. It looks Python-ish but its keywords
are doge-speak and several rules differ sharply — **do not** transliterate Python. This cheat sheet is
enough to write most programs correctly. For exact stdlib signatures see `references/stdlib.md`; the
authoritative spec is `docs/SYNTAX.md`, `docs/GRAMMAR.md`, `docs/STDLIB.md`, `docs/CLI.md`,
`docs/ERRORS.md` (repo-relative).

## The rules that bite first

These are the ones Python instinct gets wrong. Internalize them before writing:

- **Every script ends with `wow`** on its own line at top level. Forgetting it is a compile error.
- **`def`, `class`, `print`, `try`/`except` do not exist.** Use `such` (function), `many` (object),
  `bark` (print), `pls`/`oh no` (try/catch).
- **Function and object definitions close with `wow`** aligned under the definition. Control-flow blocks
  (`if`/`elif`/`else`/`for`/`while`/`pls`/`oh no`) close by **dedent only — no `wow`**.
- **Declare before use:** `such x = ...` introduces a name; assigning to an undeclared name is a compile
  error (this catches typos). Reassign with `x = ...`; a second `such x` in one scope is an error.
- **Read a name only where every path set it**: one set only inside an `if`/loop needs
  `such x = none` first. Loop and `oh no` names live only in their block, with a name of their own.
- **Indent with spaces, never tabs.** A tab in leading whitespace is a compile error.
- **`pls` opens its block bare (no `:`)**; the catch header is `oh no name!` — ending in `!`, not `:`.
- **`/` always returns a Float** (`5 / 2` is `2.5`); use `//` for integer division. Comparisons do not
  chain: write `1 < x and x < 10`.

## Keyword map

| Doge | Means | Doge | Means |
|---|---|---|---|
| `such x = v` | declare variable (`let`) | `bark e` | print |
| `such f much a, b:` … `wow` | define function | `bonk e` | raise (catchable) |
| `such f:` … `wow` | function, no params (`much` omitted) | `amaze cond` | assert (opt. `, msg`) |
| `many Name:` … `wow` | define object/class | `pls` … `oh no err!` … | try / catch |
| `many Child much Parent:` | inherit | `bork` | break |
| `much` | intro params, or parent class | `continue` | continue |
| `many rest` (last param/target) | trailing collector | `return e` | return (`none` if omitted) |
| `so name` | import module | `super.m(a)` | call parent method |
| `so NAME = v` | constant (no reassign) | `very x = v` | reassign (flavored `x = v`) |

Universal keywords: `if elif else for while in return continue and or not true false none`.
`in` is both the `for` iterable introducer and the membership operator (`x in xs`). `def` and `class`
are reserved: writing one is a compile error whose hint shows the Doge form. `self` is not a keyword,
just the name a method's receiver is bound to.

## Core forms

```doge
so nerd                          # import (top level only)
so GREETING = "much hello"       # constant

such greet much name, mood = "happy":     # default must be a literal
    return "much hello {name}, very {mood}"   # {expr} interpolation
wow

such shibes = ["kabosu", "cheems"]
such ages = {"kabosu": 18}       # dicts are insertion-ordered

for name in shibes:
    if name == "walter":
        bork                     # break; blocks close by dedent, no wow
    bark greet(name)

pls
    such n = int(gib("age? "))   # gib reads a line; int, len, sorted, … are builtins
oh no err!
    bark "very error: " + err    # err is a structured Error; str()s to its message
```

Objects, inheritance, `self`, `super`:

```doge
many Animal:
    such init much name:         # `init` is the constructor
        self.name = name         # fields appear on first assignment
    wow
    such speak:
        return self.name + " makes a sound"
    wow
wow

many Shibe much Animal:
    such speak:                  # override
        return self.name + " says bork"
    wow
wow

such s = Shibe("kabosu")         # Shibe(...) builds an instance; arity checked vs init
bark s.speak()
```

## Semantics worth knowing

- **Numbers.** `Int` is arbitrary precision (never wraps; past 32 MiB per Int/Decimal it is a
  catchable `Overflow`). `/` → Float, `//` → integer, `**` → power
  (right-assoc). Int literals also come as `0xff`, `0o755`, `0b1010`; a single `_` may separate digits
  (`1_000_000`); `9lives`, `1if`, and `010` are errors. A Float
  literal may take an exponent (`2.5e-3`, `1E5`, `1e300`; always a Float), and
  a Float prints as the shortest text that reads back, scientific below 0.0001 or from 1e16 (`1e-5`,
  `1e16`), plain otherwise (`0.0001`, `3.0`). Floats are IEEE 754 doubles (`inf`, `NaN`;
  NaN equals nothing and sorts last). An Int never becomes `inf`: one past the largest Float mixed
  with a Float is a catchable `Overflow`. `Decimal` (exact,
  via `dec("19.99")`, no literal) is for money; it mixes with Int but **mixing Decimal with Float is a
  catchable `TypeError`**; convert one side.
- **Strings** are character-indexed (`"héllo"[1]` is `"é"`); `Bytes` (via `bytes(x)`) are
  byte-indexed. Negative indices and slices work: `xs[-1]`, `xs[1:3]`, `xs[::-1]`.
- **Interpolation** `"{expr}"` holes render any expression with its display form. Write `\{` for a
  literal brace. A spec formats a hole: `"{p:,.2f}"`, `"{n:>6}"`, `"{n:03}"`, `"{n:x}"`, `"{r:.1%}"`
  (`[[fill]align][sign][0][width][,|_][.precision][type]`).
- **Raw** `r"\d+"`: no escapes, no holes. **Multiline** `"""` ends its line; the closing `"""`
  starts one, and its indentation is stripped from every line.
- **Escapes** recognized in strings: `\n \t \r \0 \" \\ \{ \} \xNN \u{…}` (`\xNN` = two hex digits
  `00`–`7f`; `\u{…}` = 1–6 hex, a Unicode scalar). CRLF wire protocols write `"…\r\n"`; any other `\c`
  is a lex error.
- **Truthiness** follows Python: `0`, `""`, `[]`, `{}`, `set()`, `none`, `false` are falsy. `and`/`or`
  short-circuit and yield a **Bool**, not the operand.
- **Membership:** `x in xs` (element / dict key / substring), `x not in xs`.
- **`{1, 2}` is a Set, `{}` an empty Dict** (empty Set: `set()`). Keys: Int, Str, Bool, `none`.
- **Ternary:** `a if cond else b` (the `else` is required).
- **Destructuring:** `such a, b = [1, 2]`, swap `a, b = b, a`, rest `such head, many rest = xs`.
- **Augmented assignment** covers every arithmetic and bitwise operator
  (`+= -= *= /= //= %= **= &= |= ^= <<= >>=`) on any assignable target: `count += 1`, `xs[i] *= 2`.
- **Functions are values** (`such g = greet`); so are classes and bound methods (`xs.append`).
- **Keyword arguments** (`greet("k", mood = "sleepy")`) work **only** when Doge knows the function at
  compile time: a top-level function, a constructor, an imported module function, or a builtin's
  optional parameters (`sorted(xs, reverse = true)`). On a **method, a stored function value, or a
  nested function, pass positionally**: a keyword there is a compile error.
- **`range(...)` is lazy, not a List**: `list(range(n))` makes one. Checks: `type(x) == "Int"`,
  `isa(x, Animal)`.
- **Errors are structured.** `oh no err!` binds `err` with `.type` `.message` `.file` `.line`. Types:
  `TypeError`, `DivisionByZero`, `Overflow`, `IndexOutOfBounds`, `KeyError`, `ValueError`, `IOError`,
  `AttrError`, `Bonk`, `AssertError`, `RecursionLimit`, `NameError`. Re-raise unchanged with `bonk err`.
- **Methods** are called on the value, not imported: `xs.append(1)`, `d.keys()`, `s.split(",")`,
  `s.upper()`, `parts.join(", ")`. Every search is `index_of`: `none` (never `-1`) when absent. A
  List, Dict, or Set method read without a call (`such push = xs.append`) is a bound method that
  mutates `xs` when called; Bytes and Str methods are called directly.
- **Imports & modules** live at the top level. The math module is `nerd` (there is no `math`); others
  include `fetch` (files) and `howl` (net/HTTP). Every module and member is in
  `references/stdlib.md`. A `so name` that matches no stdlib loads the sibling `name.doge`; a module
  file holds **only** definitions.

## Running, checking, testing

- `doge check script.doge` (or files and directories): every compile error and warning a build
  would report, no build; silent when clean. **Fastest way to validate a script.** `--format json`
  for JSON lines; `--deny-warnings` fails on a warning.
- `doge explain E0301`: what an error code (shown as `(error E0301)` after the headline) or a runtime
  error kind (`ValueError`) means and how to fix it.
- `doge bark script.doge [args…]`: compile (cached) and run; `args…` reach the script via `env.args()`.
  `doge bark -` (or `doge < script.doge`) runs stdin.
- `doge build script.doge`: compile the native binary to `./<name>` (`-o <path>`, `--target <triple>`).
- `doge fmt [paths…]`: format in place (default: the project); `--check`/`--diff` for CI.
- `doge repl` (or bare `doge`): interpreter session, no build; `:help` lists its commands.
- `doge new <name>` / `doge init`: create a project in a new or the current directory; inside one, `bark`,
  `build`, and `check` need no path, and `--locked` (before the path) refuses to change `doge.lock`.
- `doge update [dependency]`: re-resolve git dependencies and rewrite `doge.lock`.
- `doge cache clean`: empty the build cache; `doge cache dir` prints where it is.
- `doge lsp`: the language server. `doge help [command]`: every option.
- `doge test [paths…]`: runs each `test_*.doge` file's top-level code, then every zero-arg function
  named `test…` (`--filter <text>`); assert with `amaze`:

```doge
such test_addition:
    amaze 1 + 1 == 2
wow
```

## Workflow for a new program or feature

1. **Sketch the shape first**: which top-level functions/objects, which stdlib modules. Grep
   `examples/` for a similar `.doge` and match its style.
2. **Write the script.** Keep `wow` discipline: every `such f`/`many N` and the file itself.
3. **Validate:** run `doge check` for fast syntax feedback, then `doge bark` to run it. If you touched
   the language itself (this repo), a feature ships an `examples/*.doge` that runs as an integration
   test — a `.out` sibling asserts its stdout.
4. **Read the error, don't guess.** Doge errors carry a code (`E0301`), `file:line:column`, a caret
   under the range, and a `such fix:` hint (`doge explain <code>`); a runtime error also lists the
   calls that led there. Raw `rustc`/Rust output is a compiler bug, not your script's fault.

## When to read more

- Exact signatures for every builtin, collection method, and stdlib module member →
  `references/stdlib.md`.
- A subtle semantic (closure capture, slice clamping, `super` rules, pack/thread copy semantics, DSON
  octal numbers) → the authoritative `docs/SYNTAX.md` and `docs/STDLIB.md`.
- Working examples of every feature → the repo's `examples/*.doge`.
