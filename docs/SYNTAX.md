# Doge Syntax

Keywords, literals, and every statement form in the language. For the formal
grammar see [GRAMMAR.md](GRAMMAR.md); for builtins and modules see
[STDLIB.md](STDLIB.md).

## 1. Keywords

### 1.1 Doge keywords

| Keyword | Context | Meaning | Example |
|---|---|---|---|
| `pls` | statement | `try` (opens its block bare, no `:`) | `pls` |
| `oh no` | after `pls` block | `catch` (binds the error, or nothing when bare; header ends in `!`, not `:`) | `oh no error!` |
| `anyway` | after `pls` (or `oh no`) block | `finally` (cleanup that runs on every way out; opens its block bare) | `anyway` |
| `bonk` | statement | `raise` (raises an `Error` object as is, any other value as a catchable `Bonk` whose message is that value) | `bonk "much fail"` |
| `amaze` | statement | `assert` (a no-op when the condition holds, else a catchable `AssertError`) | `amaze age > 0` |
| `bork` | inside a loop | `break` | `bork` |
| `bark` | statement | print/output/execute | `bark "much hello"` |
| `wow` | after a definition body | closes a function or object definition | `wow` |
| `wow` | end of file | required script terminator | `wow` |
| `such` | name + `=` | variable declaration (`let`) | `such age = 7` |
| `such` | name + `:` block | function definition (there is no `def`) | `such greet much name, mood:` |
| `much` | after a function name | parameter list introducer | `such greet much name, mood:` |
| `much` | where a value goes | lambda: a function value whose body is one expression (§6) | `much x: x * 2` |
| `many` | name + `:` block | object/struct definition | `many Shibe:` |
| `many` | after an object name | parent-class introducer for inheritance | `many Corgi much Shibe:` |
| `many` | last target/param | trailing collector (variadic param, or destructuring rest) | `such head, many rest = xs` |
| `many` | call argument | spread a List into separate arguments (§6) | `add3(many nums)` |
| `super` | inside a method | call a parent's method, skipping the override | `super.init(name)` |
| `so` | top-level, bare name | import | `so nerd` |
| `so` | with `=` | constant (immutable binding), also in a class body | `so PI = 3.14` |
| `aka` | after an import's module | the name the import binds instead | `so nerd aka n` |
| `very` | statement start | reassignment (flavored alias for plain `x = ...`) | `very age = 8` |

`such` and `so` are contextual keywords: the token(s) following them disambiguate
the meaning (`such name =` is a variable, `such name … :` is a function; `so name =`
is a constant, bare `so name` is an import). This is handled naturally by a
hand-written recursive-descent parser (same technique as `async` in other languages).
`much` introduces what follows a name: a function's parameters in a function
header (`such greet much name:`), or the parent class in an object header
(`many Corgi much Shibe:`). With no name before it, where a value goes, it begins a
lambda (`much x: x * 2`).

`oh no` is a compound keyword: the lexer fuses adjacent `oh` + `no` tokens.

### 1.2 Universal keywords

`if`, `elif`, `else`, `for`, `while`, `in`, `return`, `continue`,
`and`, `or`, `not`, `true`, `false`, `none`

`in` has two jobs: it introduces the iterable in a `for` header (`for x in xs:`)
and, everywhere else, it is the membership operator (see §3).

### 1.3 Reserved words

`def` and `class` lex as keywords but start no statement. Writing one is a compile
error whose hint shows the Doge form: `no def here` with `such greet much name: is
the way`, and `no class here` with `many Name: is the way`. Neither can name a
variable, function, or field.

## 2. General shape

- Indentation-based blocks; a `:` at the end of a line opens a block (Python-style).
  Exception: error handling. `pls` opens its block bare (no `:`), and `oh no name!`
  ends in `!` instead of `:` (it's an exclamation, after all).
- `#` starts a comment to end of line.
- Statements end at newline; no semicolons.
- Function and object definitions must close with `wow` on its own line, aligned
  with the definition it closes. Control-flow blocks (`if`, `for`, `while`, `pls`/
  `oh no`) end by dedent alone, no `wow`.
- Every script must end with `wow` at top level. A missing `wow`, whether after a
  definition or at the end of the script, is a friendly compile error
  (`very incomplete. such missing wow.`, [E0202](../crates/doge-compiler/ERROR_INDEX.md#e0202-missing-wow)).
- Indent with spaces, never tabs. A tab in leading whitespace is a friendly compile
  error (`"very tab. much confuse."` with the hint `such fix: indent with spaces`).
  Doge picks one way to avoid the space-vs-tab ambiguity that bites Python.
- Comparisons do not chain. `1 < x < 10` is a compile error; write `1 < x and x < 10`
  (`such fix: use and`).
- Lines join implicitly inside brackets. A newline inside an unclosed `(`, `[`, or `{`
  does not end the statement, so list and dict literals may span multiple lines.

## 3. Literals and types

Dynamic value types (all runtime-checked):

| Type | Literal examples |
|---|---|
| Int | `42`, `-7`, `0xff`, `0o755`, `0b1010`, `1_000_000` (arbitrary precision: an Int never wraps, it just grows, up to the size limit below) |
| Float | `3.14`, `2.5e-3`, `1e300` (an IEEE 754 double; see §3, numeric semantics) |
| Decimal | exact base-10 from `dec("19.99")`, no literal; for money and any exact fractional maths (see §3 and [STDLIB.md](STDLIB.md)) |
| Str | `"much wow"` (double quotes, escapes below, `{expr}` interpolation, raw `r"…"`, multiline `"""…"""`); text operations are methods, `s.split(",")`, `s.upper()`, `s.index_of("wow")` (see [STDLIB.md](STDLIB.md#str-methods)) |
| Bytes | raw binary data from `bytes(...)` or a binary `fetch` read, no literal; byte-based, so `b[i]` is an Int 0–255 and `len` counts bytes; sub-sequence search with `b.index_of` / `b.split` / `b.contains`; renders to text with `b.hex()` / `b.b64()` and back with `s.from_hex()` / `s.from_b64()` (see [STDLIB.md](STDLIB.md)) |
| Bool | `true`, `false` |
| None | `none` |
| List | `["kabosu", "cheems"]` |
| Dict | `{"name": "kabosu", "age": 18}`, `{1: "one", true: "yes"}`; `{}` is an empty Dict. Keys are Int, Str, Bool, or `none` |
| Set | `{"kabosu", "cheems"}`, distinct elements of those same key types; `set()` is an empty Set, `set(items)` builds one (see [STDLIB.md](STDLIB.md#set-methods)) |
| Range | `range(10)`, `range(0, 10, 3)`: Ints made as they are walked, never stored; works with `for`, `len`, `in`, indexing and slicing; `list(r)` makes a List (see [STDLIB.md](STDLIB.md#ranges)) |
| Function | `such name much params:` definitions |
| Object | instances of `many Name:` definitions, errors included: `oh no err!` binds an instance of `Error` or a class inheriting it (see §7) |
| Class | a `many Name:` definition used as a value: a callable that builds an instance (see §8) |
| Method | a method read off its receiver as a value, `such speak = kabosu.speak` or `such push = xs.append`; calling it runs the method on that receiver (see §8) |
| Socket | a network handle from the `howl` module: a TCP listener or connection; opaque, closes when dropped (see [STDLIB.md](STDLIB.md)) |
| Pup | a function running on its own thread, from `pack.zoom`; opaque, waited on with `pack.fetch` (see [STDLIB.md](STDLIB.md)) |
| Bowl | a channel from `pack.bowl` that pups pass values over; opaque, shared across threads (see [STDLIB.md](STDLIB.md)) |

Operators: `+ - * / // % ** == != < <= > >= in and or not`, the bitwise
operators `& | ^ ~ << >>`, membership `x in xs` and `x not in xs`, indexing
`xs[0]`, slicing `xs[1:3]`, string concatenation with `+`. Truthiness follows
Python (empty string/list/dict/set/range, `0`, `none`, `false` are falsy).

`type(x)` names a value's type as a Str from the table above (`type(3.0) == "Float"`),
or an object's class (`"Shibe"`); `isa(x, Class)` tests whether `x` is an object of
`Class` or of a class inheriting from it (see §8 and
[STDLIB.md](STDLIB.md#builtins-no-import-needed)).

Braces make a Dict or a Set, decided by the first item: `{k: v, …}` is a Dict and
`{a, b, …}` a Set, and mixing the two forms in one literal is a compile error. `{}`
is an empty Dict. A Dict key or Set element must be an Int, Str, Bool, or `none`;
anything else is a catchable `TypeError` when the literal runs.

`==` and `!=` take any two values; `<`, `<=`, `>`, `>=` order numbers, Strs, Bytes,
and Lists. Both are spelled out in §3.1.

`*` repeats a Str or List when its other operand is an Int, in either order:
`"ab" * 3` and `3 * "ab"` are both `"ababab"`, while `[0] * 3` is
`[0, 0, 0]`. A zero or negative count produces an empty sequence, and so does an
empty Str or List with any count (`"" * 10 ** 30` is `""`). List repetition
is shallow: repeated nested Lists and Objects still refer to the same values.
An Int too large to use as a repetition count, or a result too large to allocate,
raises a catchable `Overflow` instead of panicking.

`**` is exponentiation: `2 ** 10` is `1024`. It is right-associative
(`2 ** 3 ** 2` is `2 ** 9`) and binds tighter than a unary minus on its left, so
`-2 ** 2` is `-(2 ** 2)`, but its exponent may be a unary expression, so
`2 ** -1` is `0.5`. `Int ** <non-negative Int>` stays an Int (arbitrary precision,
so it never wraps); a negative exponent or any Float operand yields a Float, and
`0 ** <negative>` is a catchable `DivisionByZero`. An Int to a negative Int power is
the exact value `1 / (base ** n)` rounded once, so `10 ** -400` is `0.0`. A power past the size limit for
one number (see §3, numeric semantics) is a catchable `Overflow`.

The bitwise operators `& | ^ << >>` and unary `~` work on Ints (anything else is
a catchable `TypeError`), except that `|`, `&`, `^`, and `-` on two Sets are union,
intersection, symmetric difference, and difference ([STDLIB.md](STDLIB.md#set-methods)). Their precedence follows Python: loosest to
tightest `|`, `^`, `&`, then the shifts `<< >>`, all sitting between the
comparisons and `+`/`-`. `>>` is an arithmetic (sign-preserving) shift. Because an
Int is arbitrary precision, `<<` never drops significant bits: `1 << 70` is a real
number, not a wraparound. A negative shift count is a catchable `ValueError`, and a
left shift whose result would pass the size limit for one number (`1 << 2 ** 62`) is a
catchable `Overflow`.

**Negative indexing and slicing.** An index may be negative, counting from the
end: `xs[-1]` is the last element and `"kabosu"[-1]` is `"u"`. A slice
`xs[start:end:step]` returns a new List (or, for a Str, a new Str), with every
part optional: `xs[1:3]`, `xs[:2]`, `xs[3:]`, `xs[:]`, `xs[::2]`, and the
reversing `xs[::-1]` all work. Bounds count from the end when negative and clamp
when out of range (never an error); a `step` of `0` is a catchable `ValueError`, and a
negative `step` walks backward. Slicing is character-based on a Str, matching
indexing. Neither depends on where in the text the position is: `s[i]` takes
constant time and a slice costs its own length, whatever characters `s` holds.

**Ternary (conditional expression).** `a if cond else b` evaluates to `a` when
`cond` is truthy and `b` otherwise, and only the taken branch runs:
`such mood = "excite" if treats > 3 else "sad"`. The `else` branch is required,
and a chain nests to the right (`a if p else b if q else c` is
`a if p else (b if q else c)`).

**Augmented assignment.** `target op= value` reads the target, applies a binary
operator, and stores the result back: available for every arithmetic and
bitwise operator (`+= -= *= /= //= %= **= &= |= ^= <<= >>=`) and on any
assignable target (a name, an item like `xs[0]`, or a field like `dog.age`). The
target's base and index are evaluated once, so `xs[next()] += 1` calls `next()`
a single time. It obeys the same rules as a plain assignment: the name must be
declared, and a `so` constant cannot be reassigned. `very` may precede it
(`very count += 1`).

Lists and dicts carry methods called on the value (`xs.append(1)`, `d.keys()`)
with no import (see [STDLIB.md](STDLIB.md)). Dicts are insertion-ordered: iterating
their keys/values and printing a dict follow the order keys were first inserted.
A `for` loop over a dict (`for k in d`) walks its keys in that same order.

String interpolation: any double-quoted string may embed expressions in `{…}`
holes, evaluated and spliced in left to right:

```doge
such name = "kabosu"
such age = 7
bark "much hello {name}, age {age + 11}"     # much hello kabosu, age 18
wow
```

A hole holds any single expression: arithmetic, a call, an index, a field, even
a nested string (`"{"wow".upper()}"`). Each hole's value is rendered with its
display form, the same text `bark` prints and `str(x)` returns, so numbers,
`none`, lists, and objects interpolate without an explicit `str(…)`. Braces are
always active: write `\{` for a literal `{` (a bare `}` outside a hole is already
literal), so a dict-looking string is `"\{\"a\": 1}"`. An empty hole `{}` and a
hole that never closes are compile errors. A hole may end with a format spec,
`"{price:.2f}"` (below).

The recognized string escapes are:

| Escape | Means |
|---|---|
| `\n` `\t` `\r` | newline, tab, carriage return (CRLF wire protocols write `"…\r\n"`) |
| `\0` | NUL (U+0000) |
| `\"` `\\` | literal quote, literal backslash |
| `\{` `\}` | literal brace (an unescaped `{` starts an interpolation hole) |
| `\xNN` | ASCII scalar from two hex digits, `00`–`7f` (e.g. `\x0d`) |
| `\u{…}` | Unicode scalar from 1–6 hex digits (e.g. `\u{1f436}` → 🐶) |

For a code point above `\x7f` use `\u{…}`; for raw non-ASCII bytes use
`bytes([…])`. Any other `\c` is a lex error. In a normal string a regex
metacharacter must double its backslash (`\\d`, `\\w`), since a bare `\d` is not a
known escape; a raw string needs no doubling.

**Raw strings.** `r"…"` keeps every character between its quotes: no escapes and no
holes, so regexes and Windows paths read as written. A raw string cannot hold a `"`;
use a normal string for that.

```doge
so hunt
bark hunt.find(r"\d{3}-\d{4}", "call 555-1234")   # 555-1234
bark r"C:\dogs\{kabosu}"                          # C:\dogs\{kabosu}
wow
```

**Multiline strings.** `"""` ends its line and opens a string whose text starts on the
next line; the closing `"""` begins a line of its own (code may follow it, as in
`""".upper()`). The closing line's indentation is removed from every content line, so
the text can sit indented with the code, and a line with text indented less than it is
a compile error. The line break before the closing `"""` is not part of the string;
leave a blank line there for a trailing newline. Escapes and holes work as in a normal
string (a hole stays on one line), a `"` needs no escape, and `#` is text. `r"""` is
the raw version.

```doge
such name = "kabosu"
such letter = """
    much hello {name},
    such multiline. very wow.
    """
bark letter     # much hello kabosu,
                # such multiline. very wow.
wow
```

**Format specs.** A hole may end with `:` and a format spec, `"{expr:spec}"`. The
first `:` outside brackets and nested strings starts it, so dict and slice colons
are unaffected (`"{xs[1:2]:>8}"`); a lambda in a hole needs parentheses. Every part
is optional, in this order:

```text
spec      = [ [ fill ] align ] [ sign ] [ "0" ] [ width ] [ grouping ] [ "." precision ] [ type ]
align     = "<" left | ">" right | "^" center
sign      = "+" always | "-" negatives only (the default) | " " a space for positives
"0"       = pad a number with zeros after its sign
width     = the least width, in characters (at most 65535)
grouping  = "," or "_" every three digits; "_" every four with x X o b
precision = digits after the point (with f, e, or %)
type      = "f" fixed | "e" scientific | "%" percent | "x" "X" "o" "b" an Int in base 16, 16, 8, 2
```

```doge
such price = 1234.5
bark "{price:.2f}"            # 1234.50
bark "{price:,.2f}"           # 1,234.50
bark "{42:>6}|"               #     42|
bark "{"doge":*^10}"          # ***doge***
bark "{0.257:.1%}"            # 25.7%
bark "{3:+}"                  # +3
bark "{7:03}"                 # 007
bark "{255:x} {5:b}"          # ff 101
bark "{1500000.0:.2e}"        # 1.50e6
wow
```

Without a type, the value's display form is padded: a number aligns right, anything
else left. `f`, `e`, and `%` take an Int, Float, or Decimal and round half away from
zero on its exact decimal digits; a Float's are the shortest that read back as it, the
ones `bark` shows, so `"{2.675:.2f}"` is `2.68`, as `nerd.round(2.675, 2)` is. Without
a precision they write every digit the number has (`"{0.25:%}"` is `25%`, and `f` keeps
a Float's `.0`). The exponent prints the way Doge prints Floats (`1.5e6`, `2e-7`), and
nothing depends on the locale. The spec is fixed text, so its shape is checked at
compile time (`E0117`–`E0121`; a spec cannot hold a `{…}` hole, so pad to a computed
width with `str(x).pad_start(w)`). Whether it suits the value is known only at run
time: `x` on a Float, `f` on a Str, or a sign, `0`, or grouping on a non-number is a
catchable `TypeError`.

**Strings inside collections.** A Str prints as its own text, but a List or Dict
shows each Str in it, keys included, as a literal: in double quotes, with `"`, `\`,
and `{` escaped, `\n` `\t` `\r` `\0` for those characters, `\xNN` for any other
ASCII control character, and `\u{…}` for a character a terminal would not show (a
format character such as U+200B). Printable non-ASCII text stays as it is. So
`bark ["a\"b", "x\{y}"]` prints `["a\"b", "x\{y}"]`, text that reads back as the
same List. `bark`, `str()`, interpolation, and error messages all show a collection
this way, and the REPL echoes a Str result in the same literal form.

`and` and `or` always evaluate to a Bool and short-circuit: `a or b` skips
`b` when `a` is truthy, `a and b` skips `b` when `a` is falsy. The result is the
truthiness of the deciding operand as a `true`/`false`, never the operand value
itself.

Membership: `x in xs` and its negation `x not in xs` test whether `x` is
contained in `xs`, always yielding a Bool. What "contained" means follows the
right-hand type: a List tests element membership (using `==`, so `1 in [1.0]` is
`true`), a Dict tests whether `x` is one of its keys and a Set whether it is one of
its elements (`x` must then be a key type: `1.5 in d` is a catchable `TypeError`),
and a Str tests whether `x` is a substring. `in` does not chain, so write `a in b and b in c`, not
`a in b in c`. `not` binds looser than membership, so `not x in xs` means
`not (x in xs)`, the same as `x not in xs`. Any other right-hand type, and a
non-Str left-hand side of a Str test, is a catchable `TypeError`.

A List or Dict may contain itself (`xs.append(xs)`). Printing marks the spot where
it loops, `[1, [...]]` or `{"me": {...}}`. Comparing one (`==`, `in`, `List.index_of`,
`List.remove`, sorting) never ends, so Lists and Dicts nested more than 1000 deep raise
a catchable `RecursionLimit`. Any depth prints, and freeing a value never overflows the
stack.

```doge
such pets = ["kabosu", "cheems"]
bark "cheems" in pets                 # true
bark "doge" not in pets               # true
such ages = {"kabosu": 18}
bark "kabosu" in ages                 # true, dict membership tests keys
bark "bos" in "kabosu"                # true, substring
wow
```

Numeric semantics: `/` on Ints and Floats returns a Float (on a Decimal, a Decimal),
`//` is integer division, Int and Float mix freely with automatic promotion.
Comparing an Int with a Float (`==`, `<`, …) is exact, never rounded:
`2 ** 53 + 1 > 2.0 ** 53` is `true`, though no Float holds that Int. An **Int is
arbitrary precision**: arithmetic never wraps, it just keeps more digits, up to the size
limit below (`2 ** 200`, a 60-digit factorial, and a literal larger than a machine word are
all exact). The one place a whole number must still fit a machine
int is where the runtime unavoidably needs one: a list/string index or
a `range` bound, and a value too large there is a **catchable** error (`IndexOutOfBounds`
or `ValueError`), never a crash. Likewise `float()` of an Int or Decimal past the
largest Float (about 1.8e308), or such an Int or Decimal passed to a library member that needs a Float
(such as `nerd.sqrt` or `nap.rest`), is a catchable `Overflow`, never infinity.

Where an Int meets Float math the answer is exact or a catchable `Overflow`, never a
silent infinity or NaN. `/` on two Ints divides the exact numbers and rounds once, so
`10 ** 400 / 10 ** 399` is `10.0`; a quotient past the largest Float
(`10 ** 400 / 3`) is an `Overflow`. Any other operator that mixes an Int with a Float
(`+ - * / // % **`) raises an `Overflow` when that Int is past the largest Float
(`10 ** 400 + 0.5`); make the Float a Decimal to keep such math exact
(`10 ** 400 + dec("0.5")`).

**A Float is an IEEE 754 double**, so Float math itself can give infinity and NaN
("not a number"): `10.0 ** 400` is `inf`, `-(10.0 ** 300) * 10.0 ** 300` is `-inf`,
and `float("inf") - float("inf")` and `(-1.0) ** 0.5` are NaN. A result too small for
a Float is `0.0`. `bark` prints them as `inf`, `-inf`, and `NaN`, and `float()` reads
`"inf"`, `"infinity"`, and `"nan"` in any case, with an optional sign. NaN equals
nothing, not even itself (`nan == nan` is `false`, `nan in [nan]` is `false`), and it
has no order, so `<`, `<=`, `>`, `>=` with a NaN on either side are `false`. Sorting
puts every NaN after all the other numbers, so `max` of numbers with a NaN among them is NaN
and `min` is the smallest other number.
Infinity compares and sorts like any other number. No Int is NaN or infinite, so `int()`,
`nerd.floor`, `nerd.ceil`, and `nerd.round` of a NaN are a catchable `ValueError` and of an
infinity a catchable `Overflow`. Float `/`, `//`, and `%` by zero are a catchable
`DivisionByZero`, never infinity. Float `//` is derived from the IEEE remainder, so it
agrees with `%`: `1 // 0.1` is `9.0`, because `1 % 0.1` is `0.09999999999999995`, and
`a == (a // b) * b + a % b` holds as closely as Float math allows. A `%` result takes
the divisor's sign, a zero one too (`-4.0 % 2.0` is `0.0`).

**Int literals.** An Int literal is decimal digits (`42`), or hex, octal, or binary digits
after `0x`, `0o`, or `0b` (`0xff`, `0o755`, `0b1010`; prefix and hex digits in either case).
In any number literal a single `_` may separate two digits, or follow a base prefix, to group
them: `1_000_000`, `0x_dead_beef`, `0.000_1`, `1e1_0`. A number glued to letters (`9lives`),
a stray `_` (`1_`, `1__0`), or a digit outside its base (`0b12`) is a compile error, and so is a
keyword glued on (`1if`: write `1 if`). A decimal Int may not start with `0` (`010` is an error
naming both readings, `0o10` and `10`), except for zeros alone (`0`, `00`); a Float may (`0.5`,
`0e5`). `doge fmt` keeps every literal as written.

**Float literals and printing.** A Float literal is digits with a fraction (`3.14`), an
exponent (`1e300`, `2.5e-3`, `1E5`, `6.02e+23`), or both. A literal with an exponent is
always a Float, so `1e5` is `100000.0`, and an `e` with no digits after it (`1e`) is a
compile error. A literal past the largest Float (`1e400`) is a compile error; one too small for a Float (`1e-400`) is `0.0`, as in Float math. A Float
prints as the shortest digits that read back as the same Float: in plain notation, a whole
number keeping its `.0`, when its decimal exponent is from -4 to 15 (`0.0001`, `3.0`,
`1000000000000000.0`), and in scientific notation otherwise (`1e-5`, `1e16`,
`1.152921504606847e18`, `-2.5e-7`), with no `+` in the exponent. Negative zero prints as
`-0.0`. `bark`, `str()`, interpolation, `json.emit`, the REPL, and error messages all
print a Float this way, and the printed text written as a literal (or read by `float()`)
is the same Float again.

**Size limit.** One Int or Decimal holds at most 32 MiB: 2^28 bits for an Int, about
80 million digits for a Decimal. A Decimal counts every digit it takes to write it out
in full, integer part and fraction, so `dec("1e999999999")` is past the limit even
though its text is short. An operation whose result would pass the limit (`**`, `<<`,
`*`, `+`, `-`, Decimal `/`, `//`, `%`) raises a catchable `Overflow` before it computes
anything, so `(2 ** 62) ** 4000000000` fails at once instead of exhausting memory or
running for hours. Reading a number that large with `int()`, `dec()`, `json.parse`, or
`dson.parse` is a catchable `Overflow` too. Everyday numbers never come close:
`2 ** 100000`, with 30103 digits, is under a thousandth of the limit. String indexing and `len()` count characters, not
bytes; `Bytes` is the byte-based counterpart, where indexing and `len()` count bytes.

**Decimal** is the exact base-10 companion to `Float`, for money and any maths that
must be exact: `dec("0.1") + dec("0.2")` is exactly `dec("0.3")`, where the binary
`Float` `0.1 + 0.2` is not. A Decimal is built with the `dec(...)` builtin (no
literal), prints at its own scale (`dec("0.10")` shows `0.10`, `dec("0.00")` shows `0.00`),
and compares by value (`dec("0.10") == dec("0.1")`). Far from 1 it prints in scientific
notation, every digit kept, in a Float's style: when its first digit lies more than 6
places after the point (`dec("0.0000001")` shows `1e-7`, `dec("1.50e-7")` `1.50e-7`), or
when it is held to a power of ten of 16 or more (`dec("1.5e30")` shows `1.5e30`, while
`dec("1e30") + 0`, a whole number, shows all 31 digits). It mixes with `Int` (both are exact, so `1 + dec("0.5")`
is `dec("1.5")`), but **not** with `Float`: mixing an exact Decimal with an inexact
Float in arithmetic is a catchable `TypeError` (convert one with `dec()`/`float()`).
`Decimal / Decimal` stays a Decimal, exact when the division terminates within 100
significant digits and rounded there otherwise ([STDLIB.md](STDLIB.md#decimal)).

A Decimal's **scale** is how many digits it keeps after the point (negative for a
whole number held to a power of ten, as `dec("1.5e3")` is). Each result's scale
follows one rule per operation, whatever the operands' values, a 0 or a 1 included:

| Result | Scale |
| --- | --- |
| `dec(text)`, `json.parse` with `{"numbers": "decimal"}` | as written: `dec("1.50")` has 2, `dec("1.5e3")` has -2 |
| `dec(int)`, `dec(bool)`, and an Int operand | 0 |
| `dec(float)` | that of the shortest form `bark` shows |
| `x + y`, `x - y`, `x % y` | the larger of the two: `dec("2.5") - dec("0.00")` is `2.50` |
| `x * y` | the sum of the two: `dec("2.50") * 1` is `2.50`, `dec("1.00") * dec("2.50")` is `2.5000` |
| `x ** n` | n times `x`'s: `dec("1.00") ** 2` is `1.0000` |
| `x / y` | `x`'s minus `y`'s, or more when an exact quotient needs it: `dec("0.00") / 5` is `0.00` |
| `x // y` | 0 |
| `-x`, `nerd.abs(x)` | `x`'s |
| `nerd.round(x, digits)` | `digits` when `x` has more places, else `x`'s; 0 for a negative `digits` |

Builtins such as `len`, `str`, `int`, and `range` are always in scope, with no
import; the list and their exact behaviour are in
[STDLIB.md](STDLIB.md#builtins-no-import-needed). Any binding may take a
builtin's name, and then means the binding in its whole scope: after a top-level
`such len = 3`, `len` is that variable everywhere in the file (functions
included), and a parameter named `range` is the parameter throughout its
function. A loop variable, a caught error's name, and a comprehension variable
are in scope only inside their loop, handler, or comprehension, so only there
do they hide the builtin: `max` before and after `for max in xs:` is the
builtin, as it is in a function written outside the loop. Shadowing a builtin
is a warning (`very shadow. much builtin.`), since the builtin is out of reach
there. The built-in classes (`Error`, `KeyError`, …)
follow the same rule: a class, function, or variable of that name shadows the
class in its scope, with the same warning, while runtime errors still raise the
built-in class. A `much Error` parent means that binding too, so after `such
Error = 5`, `many Oops much Error:` is a compile error.

### 3.1 Equality and ordering

**Equality.** `==` and `!=` compare any two values and never raise for a type
mismatch: values of different types are unequal (`1 == "1"`, `true == 1`, and
`none == false` are all `false`), with one exception, numbers.

- **Numbers** compare by value across Int, Float, and Decimal: `1 == 1.0`,
  `1 == dec("1")`, and `dec("1.0") == dec("1")` are `true`. Every pair compares exactly,
  with nothing rounded first: a Float is the binary fraction it holds, so
  `dec("0.5") == 0.5` is `true` but `0.1 == dec("0.1")` is `false` (the Float `0.1` is a
  hair above one tenth), just as `2 ** 53 + 1 == 2.0 ** 53` is `false`. An infinity
  equals no Int or Decimal (`dec("1e400") == float("inf")` is `false`). To compare in
  one type, convert first: `dec(0.1) == dec("0.1")` or `0.1 == float(dec("0.1"))`.
- **NaN** equals nothing, itself included: `nan == nan`, `[nan] == [nan]`, and
  `nan in [nan]` are `false`, even for the very same List (`xs == xs` with a NaN in
  `xs`).
- **Strs and Bytes** are equal when they hold the same characters or bytes.
- **Lists** are equal when they have the same length and equal items in the same
  order (`[1, 2] == [1.0, 2]`); **Dicts** when they hold the same keys with equal
  values, in any insertion order; **Sets** when they hold the same elements. A
  Range equals a Range that yields the same Ints, never a List (`range(3) ==
  [0, 1, 2]` is `false`; compare `list(range(3))`).
- **Objects** are equal only when they are the same object, unless their class
  defines the `equals` hook (§8), which then decides `==`, also inside Lists and
  Dicts and for List `in`, `count`, `index_of`, and `remove`. Errors, functions,
  classes, bound methods, sockets, pups, and bowls each follow their own identity
  rule, given where each is described.
- Comparing Lists or Dicts nested more than 1000 deep (one that contains itself)
  is a catchable `RecursionLimit`, and an error inside an `equals` hook propagates.

`x in xs`, `List.contains`, `count`, `index_of`, and `remove` use this same `==`.
A Dict key or Set element is matched the same way, but only Int, Str, Bool, and
`none` can be one, so `1.0 in {1}` is a catchable `TypeError` (convert with
`int()`), and `1` and `true` are two different keys.

**Ordering.** `<`, `<=`, `>`, and `>=` order:

- two **numbers** by exact value, as `==` compares them (`dec("0.1") < 0.1` is `true`,
  and an infinity lies past every Int and Decimal); with a NaN on either side the
  answer is `false`;
- two **Strs** by Unicode code point, character by character, so `"B" < "a"`
  (compare `s.lower()` for a case-blind order); two **Bytes** byte by byte;
- two **Lists** in the order `sort` puts them in, item by item, a shorter List that
  is a prefix of the other first: `[1, 2] < [1, 3]` and `[1] < [1, 0]`.

Any other pair is a catchable `TypeError` (`cannot compare a Set and a Set`):
Bools, `none`, Sets, Dicts, Ranges, and objects have no order, and there is no
ordering hook.

**`<` versus sort order.** `sorted`, `List.sort`, `min`, and `max` need one
consistent order for the whole List, so they check every key first: all numbers,
all Strs, all Bytes, or all Lists, else a catchable `TypeError`
([STDLIB.md](STDLIB.md#sorting)). Two numbers sort exactly as `<` orders them (Int,
Float, and Decimal together), with one difference that keeps the order total:

- A NaN sorts after every other number (`sorted([nan, 1, -1])` is `[-1, 1, NaN]`),
  where `<` with a NaN is `false`. Because List `<` uses the sort order, a NaN
  inside a List compares after every number: `[1] < [nan]` is `true`, and
  `[nan] <= [nan]` is `true` though `[nan] == [nan]` is `false`.

## 4. Variables and constants

```doge
such age = 7          # declaration (let)
age = 8               # reassignment
very age = 9          # reassignment, flavored (identical semantics)
age += 1              # augmented reassignment (age = age + 1)
so PI = 3.14          # constant, reassigning is a compile error
wow
```

Declaring with `such` is required before use; assigning to an undeclared name is an
error (catches typos, unlike Python). Augmented assignment (`age += 1`, and every
other `op=` from §3) is reassignment too, so the name must already be declared
and a `so` constant cannot be its target.

Scopes are the file's top level and each function body; an `if`, loop, or
`pls` block does not start one, so a name declared inside a block is visible
after it. The rules:

- **A name is read only where it is set.** Doge checks every path to a read at
  compile time: a variable set only inside an `if`, inside a loop that may run
  zero times, or inside a `pls` body that may fail first is not set after it
  (`very unset. much maybe.`). `if true:` and a `while true:` left by `bork`
  count as always taken. Declare such a variable before the block and assign it
  inside:

  ```doge fragment
  such found = none
  for dog in dogs:
      if dog.good:
          found = dog
          bork
  bark found
  ```

- **`such` declares a name once per scope.** A second `such x` where `x` may
  already be declared is an error; drop `such` to reassign (`x = 5`). Declaring
  the same name on separate branches (`such x = 1` under `if`, `such x = 2`
  under `else`) is fine, and so is a `such` inside a loop body, which binds afresh on each pass.
- **Every top-level binding is a global.** A `such` or `so` at the top level,
  even inside a block, is visible to every function of the file. A function may
  run before the top level sets a global it reads; that read is a catchable
  `NameError` (`doge has not set later yet`) instead of a value.
- **A `so` constant is bound once.** No other `so`, `such`, loop variable,
  caught error's name, or unpacking in the same scope may rebind it, and nothing
  may assign it. A function may still use the name for a parameter or a local
  of its own, which hides the constant inside that function.

Evaluation runs left to right, and an assignment evaluates its target before
its right side: in `xs[i] = f()` the list `xs` and the index `i` are evaluated
first, then `f()`, then the store. An augmented assignment reads the current
value before the right side, so in `x += f()` a change `f` makes to `x` is
overwritten, and `xs[i] += f()` evaluates `xs`, `i`, `xs[i]`, then `f()`.

### 4.1 Multiple assignment (destructuring)

Both `such` declarations and reassignment accept several targets at once,
unpacking one right-hand value across them:

```doge fragment
such a, b = [1, 2]      # a is 1, b is 2
a, b = b, a             # swap: the right side is read in full first
such head, many rest = [1, 2, 3, 4]   # head is 1, rest is [2, 3, 4]
p, q[0], dog.age = values             # any assignable target: name, item, field
```

- The right-hand value is unpacked with the same rule a `for` loop iterates
  (§5): a List's elements, a Str's characters, a Dict's keys, a Set's elements,
  a Range's Ints, or the bytes of a Bytes value as Ints. Without a collector the
  count must match exactly; a mismatch is a catchable `ValueError`
  and a value that cannot be walked a catchable `TypeError`, not a compile error.
- A trailing `many name` collector gathers every surplus value into a List (it
  must be the last target and needs at least one fixed target before it). With a
  collector the value only needs at least as many elements as the fixed targets.
- Every target's object and index are evaluated first, left to right, then
  the whole right side, and only then is any target stored, which is what makes
  the swap `a, b = b, a` work. Targets are stored left to right.
- A comma-separated *right* side builds an implicit List, but only opposite two
  or more targets: `a, b = b, a` works, while `such z = 1, 2` is an error (write
  `such z = [1, 2]`). Augmented assignment (`+=` …) stays single-target, and `so`
  constants are single-name.
- Each destructuring name is a binding like any `such`/`for` variable, so the
  same name may not appear twice in one target list.

## 5. Control flow

```doge fragment
if age > 10:
    bark "such old"
elif age > 5:
    bark "much adult"
else:
    bark "so smol"

for shibe in shibes:
    if shibe == "walter":
        bork              # break
    bark shibe

for name, age in dog.items():   # destructure each element (see §4.1)
    bark "{name} is {age}"

while hungry:
    eat()
```

A `for` loop walks a List's elements, a Str's characters (character-based,
matching the indexing rules above), a Dict's keys in insertion order (like
`d.keys()`), a Set's elements in insertion order, a Range's Ints (made one at a
time, so `range(10 ** 12)` needs no memory up front), or the bytes of a Bytes value
as Ints from 0 to 255; looping over any other value is a catchable `TypeError`
(`cannot loop over an Int`). The
sequence is a snapshot taken when the loop starts, so mutating the value inside
the body does not change what the loop visits. `while` re-evaluates its condition
before every pass.

A `for` header may name several loop variables (`for k, v in …:`), or a trailing
`many rest` collector, to destructure each element as it is visited, the same
unpacking rule as multiple assignment (§4.1). An element that does not match the
variable count is a catchable `ValueError`.

A loop variable exists only inside its loop: reading it after the loop is an
unknown name, and two loops may use the same variable name. It needs a name of
its own, though: it may not reuse a name its scope binds otherwise (a variable,
parameter, constant, or function) or the variable of a loop around it. Each
pass binds the loop variables, and every name the body declares, afresh, so a
function made in the body keeps that pass's values:

```doge
such shouts = []
for name in ["kabosu", "cheems"]:
    such shout:
        return name + "!"
    wow
    shouts.append(shout)
bark shouts[0]()    # kabosu!
wow
```

### 5.1 Comprehensions

A comprehension builds a List, Dict, or Set from `for` clauses and `if` filters,
in place of a loop that appends:

```doge
such xs = [3, -1, 4, -1, 5]
bark [x * 2 for x in xs if x > 0]                    # [6, 8, 10]

such ages = {"kabosu": 18, "cheems": 3}
bark {name: age + 1 for name, age in ages.items()}   # {"kabosu": 19, "cheems": 4}
bark {len(w) for w in ["much", "wow", "such"]}       # {4, 3}

such grid = [[1, 2], [3]]
bark [cell for row in grid for cell in row]          # [1, 2, 3]
wow
```

- The brackets decide what it builds: `[item for …]` a List, `{key: value for …}`
  a Dict, `{item for …}` a Set. A `for` must directly follow the first item.
- A `for` clause walks its iterable like a `for` loop (§5: a snapshot, the same
  destructuring targets, a catchable `TypeError` for a value it cannot walk). Clauses
  nest left to right, outermost first, and each `if` filter after a clause keeps
  only the items for which it is truthy. An iterable or a filter is an `or`-level
  expression, so a ternary there needs parentheses; the item may be any expression,
  `a if c else b` included. A filter written before the first `for` is a compile
  error.
- Its variables exist only inside it: they never leak, never touch a name of the
  same spelling outside, and are bound afresh for each item, so a `much` function
  made in the item keeps that item's values (`[much: i for i in range(3)]` gives
  functions returning 0, 1, 2). A variable is usable in the item and in the clauses
  after the one that binds it. The first clause's iterable is evaluated outside the
  comprehension, before any of its variables exist.
- It is eager: the whole List, Dict, or Set is built when it runs. A Dict
  comprehension that repeats a key keeps the key's first position and its last
  value; a Set keeps the first of equal elements. A Dict key or Set element follows
  §3's key rule, a catchable `TypeError` otherwise.
- An unused comprehension variable is a warning; name it `_x` to say so.

## 6. Functions

```doge
such greet much name, mood:
    return "much hello {name}, very {mood}"
wow

such no_args:             # `much` omitted when there are no parameters
    bark "such function"
wow

such invite much host, mood = "excite", many guests:
    bark "{host} is {mood} to see {len(guests)} friends"
wow

invite("kabosu")                          # mood defaults, guests is empty
invite("kabosu", "sleepy", "cheems")      # guests = ["cheems"]
invite("kabosu", mood = "sleepy")         # keyword argument
wow
```

`such` defines both variables and functions: `=` after the name means variable,
`:` (with optional `much` parameters before it) means function. Every function body
closes with `wow`. Calls are conventional: `greet("kabosu", "excite")`, and a
call's argument count must match the definition (checked at compile time for a
direct call, at run time through a value).

Parameters, defaults, keyword arguments, and variadics:

- A parameter may carry a **default**: `much name, mood = "happy"`. A default must
  be a literal: a number, string, bool, `none`, a unary minus on a number, or a
  list/dict/set of literals (`much tags = {"a"}`; `set()` is a call, so not a default), so it names nothing and has no side effects. It is
  evaluated **fresh at every call**, so a `[]` default never leaks between calls.
  Required (no-default) parameters must come before defaulted ones.
- A call may pass **keyword arguments** after its positional ones:
  `greet("kabosu", mood = "excite")`. Positional arguments must come first, each
  keyword name must match a parameter and may appear once, and arguments evaluate
  left to right as written even when keywords reorder them. Every call takes them:
  a function, a constructor (`Shibe(name = "doge")`), a method
  (`shibe.greet(times = 2)`), `super.init(name, mood = "sleepy")`, a `much` function,
  a function value passed around, a module function (`utils.pad(s, width = 4)`,
  `nerd.round(x, digits = 2)`), a builtin (`sorted(xs, reverse = true)`), and a
  collection method (`xs.sort(reverse = true)`, `s.pad_start(8, fill = "0")`). Any
  parameter of a function you define may be named; a builtin's, a stdlib
  function's, and a collection method's **required** parameters are positional
  only, and their optional ones take a position or a name (`range` takes positions
  only). Where doge knows the callee at compile time (a top-level or nested
  function by name, a constructor, a module function, a builtin, `super`), a
  keyword that names no parameter, fills one twice, or names a positional-only one
  is a compile error, reported by `doge check`, the editor, and the REPL as well as
  by a build. A call through a value (a method, a stored function, a `much`
  function) binds its keywords when it runs, by the same rules and with the same
  words: `greet has no parameter mood` is a catchable `TypeError` whose `err.hint`
  shows the call shape, `greet(name, mood = …)`.
- A trailing `many rest` parameter is **variadic**: it gathers every surplus
  positional argument into a List (empty when there are none). It comes last, takes
  no default, and cannot be filled by keyword. Defaults and variadics apply to every
  call form: direct, method, or through a function value.
- A call that supplies too few or too many arguments is an arity error that names
  what the function accepts: `add2 takes 2 arguments, got 1` when exact,
  `greet takes 1 or 2 arguments, got 0` when one is optional, `pick takes 1 to 3
  arguments, got 4` for a wider range, or `party takes at least 1 argument, got 0`
  for a variadic function. A call with keywords that passes enough arguments but
  leaves a required parameter unfilled names it instead: with `such greet much
  name, mood = "happy":`, `greet(mood = "sleepy")` is `greet is missing parameter
  name` (a compile error when doge knows the callee, else a catchable `TypeError`),
  with the call shape as the hint.
- A positional argument written `many xs` **spreads** a List into separate
  arguments, the mirror of a `many rest` parameter: `add3(many [1, 2, 3])`,
  `party("kabosu", many friends)`. A call may hold any number of spreads anywhere
  among its positional arguments, and it works for every call form: functions,
  `much` functions, constructors, methods, builtins, module functions, and
  `super.init(many args)`. The value must be a List (`many` always collects into
  one); anything else is a catchable `TypeError` (`many needs a List to spread into
  the arguments, got a Dict`). Such a call binds its arguments when it runs, so its
  count is checked then, with the usual arity message; at compile time only the
  arguments written without a spread are counted, and a call already over the
  most the function takes is an error (`add3 takes 3 arguments, got at least 4`).
  Keyword arguments follow the spreads and fill parameters by name once the
  spread Lists have filled theirs by position: `add3(many [1, 2], c = 3)`; a
  keyword that names no parameter, or one the arguments before the first spread
  already fill, is still a compile error. `many` spreads only into a call: in a List, Set,
  or Dict literal it is a compile error; join Lists with `+` (`[0] + xs`).

Scope and calling rules:

- Functions nest. A `such name:` may be defined inside another function; it is
  local to the enclosing body, just like a `such` variable.
- A function name is unique within its scope. It may not repeat or shadow another
  name in the same scope (a parameter, variable, or sibling function). It may
  take a builtin's name, with a warning (§3). A function name is a fixed
  binding; reassigning it is an error.
- Functions may read and reassign every top-level name of their file, wherever
  the top level declares it. A `such`, `for` variable, or caught error introduced
  inside a function is local to that function; its parameters are locals too.
  Inside its own body a nested function's name always means the function itself.
- Closures capture enclosing variables by sharing. A nested function reads and
  writes the enclosing variables it mentions, and the sharing is live in both
  directions: a reassignment inside the closure is visible outside, and a later
  change outside is visible to the closure. Each call of the enclosing function
  makes a fresh set of captured variables, so two closures built on separate calls
  never share (a counter factory hands out independent counters).
- Missing or bare `return` yields `none`. Falling off the end of a body returns
  `none`, and `return` with no value does the same.
- A nested function is used only where everything it captures is set: calling
  it, or passing it on, before a variable it reads is set is a compile error.
- Recursion is depth-limited. A call chain more than 1000 calls deep stops with a
  catchable `RecursionLimit` rather than exhausting the machine. A closure calling itself
  counts the same way.
- Values are freed by reference counting, with no garbage collector. A
  recursive nested function holds no reference to itself, so it is freed with
  the call that made it. A cycle of references is never freed: two nested
  functions that call each other, a closure stored in a list or object it
  captures, or a collection or object that contains itself. Such a cycle lives
  until the program ends, which matters only when a long-running loop creates
  one on every pass.

### Lambdas: `much` functions as values

`much params: expression` is a function value whose body is one expression, its
result. It is a function definition without the `such name` part, so its header
follows the same rules: literal-only defaults and a trailing `many rest`. With no
parameters, write `much: expression`.

```doge
such double = much x: x * 2
bark double(21)                          # 42

such pets = [["kabosu", 18], ["cheems", 3]]
pets.sort(much pet: pet[1])              # by age

such make_adder much n:
    return much x: x + n                 # captures n
wow
bark make_adder(5)(1)                    # 6

such count_all = much many items: len(items)
bark (much x, by = 10: x * by)(4)        # 40
wow
```

- The body is greedy: it runs to the end of its expression, so
  `much x: a if x else b` returns the whole ternary. Wrap a lambda in parentheses to
  call it in place or to end it early: `(much x: x * 2)(3)`. Inside a string's
  `{…}` hole, parenthesise it too.
- The body is an expression, never a statement: `much x: bark x` and
  `much x: total = x` are compile errors. A function that needs statements is a
  nested `such name much …:` with a body and `wow`.
- A lambda behaves as a nested function: it captures what it uses by sharing,
  sees the names declared where it is written, counts toward the recursion limit,
  and has its argument count checked when called (always through a value). What it
  reads from its scope must be set where it is made. Inside a method it may use
  `self`, and `super` works inside it when it is written in a method (§8). Inside
  a function, a lambda cannot call itself through the variable it is assigned to
  (`such walk = much n: … walk(n - 1)` reads `walk` before that line finishes, a
  compile error): write a recursive function as `such walk much n:` … `wow`.
- It prints as `<function much (line 4)>`, after the line it is written on, and an
  arity error names it the same way: `much (line 4) takes 1 argument, got 2`. A
  lambda written in an imported module also names its file, as error reports
  show it: `<function much (utils.doge line 4)>`.

Functions are values:

- A function name used as a value produces a first-class function you can store,
  pass as an argument, return, and later call: `such g = greet` then `g("kabosu")`.
  Builtins (`such f = len`) and module functions (`such s = nerd.sqrt`) become
  values the same way. A class name is also a value: `such c = Shibe` produces a
  callable that builds an instance when called (see §8), so classes can be stored,
  passed, and put in collections: `such factories = [Shibe, Corgi]`. A method
  read off a value is also first-class: `such say = kabosu.speak` produces a bound
  method (the method captured together with its receiver) that dispatches as
  `kabosu.speak(...)` when called (see §8). This works for object methods and for
  collection methods alike, so `such push = xs.append` binds `append` to `xs` and
  `push(3)` mutates `xs`.
- Calling by name is checked at compile time: the argument count must match the
  definition. Calling through a variable or expression is checked at run time: a
  wrong count, or calling something that is not a function, is a catchable
  `TypeError`.
- `bark`ing a function prints `<function name>`. Two function values are equal only
  when they come from the same definition over the same captured variables, so
  `greet == greet` is `true` while two counters from a factory are not. A function
  is always truthy.

## 7. Error handling

```doge fragment
pls
    such result = risky_thing()
oh no err!
    bark "very error: " + err
```

- `pls` opens the try block bare. `oh no <name>!` binds the error and
  opens the handler; the header ends with `!` instead of `:`. The name exists
  only inside the handler, like a loop variable (§5), and is bound afresh each
  time the handler runs. A bare `oh no!` catches every error and binds nothing.
- `anyway` follows the `pls` block (or its `oh no` block) and opens a cleanup
  block, bare like `pls`. A `pls` needs an `oh no`, an `anyway`, or both.

  ```doge
  pls
      bark int("wow")
  oh no err!
      bark "very error: {err}"
  anyway
      bark "much done"                  # runs on every path
  wow
  ```

  The cleanup runs exactly once on every way out of the `pls` and `oh no`
  blocks: finishing normally, an error caught, an error not caught (no `oh no`,
  or the handler raised one itself), and a `return`, `bork`, or `continue`
  leaving them. Afterwards the pending outcome resumes: the error keeps
  propagating, the `return` returns, the loop jump happens. An error raised
  inside `anyway` replaces any pending one. A `return`, `bork`, or `continue`
  that would leave the `anyway` block is a compile error (`E0312`), since it
  would throw the pending outcome away; a loop entirely inside the block may
  use `bork` and `continue` freely. `env.exit` and a Ctrl-C stop end the
  program without running `anyway` (or any `oh no`).
- Errors are objects. `Error` is a built-in class, and every runtime error kind
  is a built-in class that inherits it. `oh no err!` binds `err` to an instance,
  whose five attributes doge keeps (assigning one is an `AttrError`; it is a compile
  error, E0510, as `self.type = …` in an error class's method, and so is an error
  class's constant or method of one of these names, such as `so hint = …`):

  | Attribute | Type | Meaning |
  | --- | --- | --- |
  | `err.type` | `Str` | its class name: a user error class's own, or one of the built-in kinds ([STDLIB.md](STDLIB.md#error-classes)), such as `TypeError` or `KeyError` |
  | `err.message` | `Str` | the plain-English message: what went wrong, without the fix hint the uncaught report adds |
  | `err.file` | `Str` or `none` | the script it was first raised in: its path inside the project (a dependency's under `<name>-<version>/`), or as given outside any project; `none` until it is raised |
  | `err.line` | `Int` or `none` | the line it was first raised at; `none` until it is raised |
  | `err.hint` | `Str` or `none` | the concrete fix the uncaught report shows as `such fix:`, or `none` when there is none |

  `type(err) == err.type` always holds. Catch by kind with `err.type ==
  "KeyError"` (exactly that class) or `isa(err, KeyError)` (that class or one
  inheriting it), so one handler can catch a whole family. An error displays (and
  interpolates, and `str()`s) as its `message`, or as its class's `show` hook
  gives it (§8), and concatenates with a `Str` (`+` and `+=`) as that same text,
  so `bark "caught: " + err` and `"caught: {err}"` always read alike; inside a
  List or Dict it shows as `<KeyError: no such key: "x">`. Two errors are equal
  only when they are the same object. Any other field is the object's own, set
  by its class; reading a missing one is a catchable `AttrError`.
- A user error is a class that inherits `Error`, or a built-in kind:

  ```doge
  many DogMissing much Error:
      such init much name, tried:
          super.init("no dog named {name}")
          self.name = name
          self.tried = tried
      wow
  wow

  pls
      bonk DogMissing("walter", ["park", "couch"])
  oh no err!
      if isa(err, DogMissing):
          bark "{err.type}: {err.name}, tried {len(err.tried)} spots"
  wow
  ```

  `Error(message)` and every class inheriting it start with the class name as
  their message, and `Error.init(message)` (reached as `super.init(message)`)
  sets it to `message`'s display form; a missing or `none` message keeps the
  class name. The built-in kinds construct the same way: `bonk
  ValueError("bad input")`.
- `bonk <expr>` raises an error. An `Error` instance raises itself: `oh no err!`
  binds that same object, its fields intact, and the first `bonk` sets its `file`
  and `line`. Re-raising a caught error with `bonk err` keeps its class, message,
  hint, and first raise location, so you can handle some errors and re-raise the
  rest: test `isa(err, KeyError)` and `bonk err` under `else`. Any other value raises a
  `Bonk` whose message is `<expr>`'s display form, the text `bark` would print
  (through the `show` hook of every object it holds), so
  `bonk "much fail"` caught by `oh no err!` gives `err.message == "much fail"`.
  `bonk DogMissing` (the class itself) is a compile error, and raising a class
  held in a variable (`such kind = KeyError`, then `bonk kind`) is a catchable
  `TypeError` with the same words; `bonk Shibe(…)` of
  a class that does not inherit `Error` warns that it raises a plain `Bonk`.
- `amaze <cond>` asserts that `<cond>` is truthy. When it holds, `amaze` does
  nothing; when it is falsy it raises a catchable `AssertError`. An optional message
  follows a comma (`amaze <cond>, <message>`) and its display form becomes
  `err.message`; without one the message is a default doge line (`such amaze. much
  false.`). The message is evaluated only on failure, so `amaze ok, expensive()`
  never calls `expensive()` while `ok` holds. `amaze x > 0, "x much wrong: {x}"` is
  the flavored equivalent of `bonk "x much wrong: {x}"` under `if not (x > 0)`, but with the
  distinct `AssertError` type so a caught assertion is recognizable. `amaze` is the
  building block of the test runner: `doge test` discovers top-level, zero-argument
  functions whose name starts with `test` and runs each, reporting pass/fail
  ([CLI.md](CLI.md)).
- Runtime errors (division by zero, missing key, wrong types for an operator),
  `bonk`s, and failed `amaze`s are catchable with `pls`/`oh no`; an uncaught error
  exits with a doge-flavored report of its type, the expression that raised it, and
  the calls that led there (see [ERRORS.md](ERRORS.md)).

## 8. Objects

```doge
many Shibe:
    such init much name, age:
        self.name = name
        self.age = age
    wow

    such speak:
        bark self.name + " says bork"
    wow
wow

such kabosu = Shibe("kabosu", 18)
kabosu.speak()
wow
```

Each method closes with `wow` at its own indentation level; the final `wow` closes
the object definition. A body may also be empty: `many Marker:` followed directly
by `wow` defines a class with no methods of its own, which suits an error class
(§7) that only names a kind of error.

Fields + methods, `self`, `init` constructor, and single inheritance. The rules:

- Objects are defined at the top level, and a class name is unique like any
  other top-level name. A `many` nested inside a function or block is a compile
  error. Method names are unique within their object.
- `Shibe(...)` builds an instance. The argument count is checked at compile
  time against `init`'s parameters; a class without `init` takes no arguments.
  `init` runs on the new object and its return value is ignored, so `Shibe(...)`
  always evaluates to the object. Otherwise `init` is an ordinary method.
- The bare class name `Shibe` is a first-class value: a callable that builds an
  instance the same way `Shibe(...)` does, so a class can be stored, passed, and
  put in a collection (the factory pattern). Called through a value the argument
  count is checked at run time against `init`, a catchable `TypeError` like any
  other indirect call. `bark`ing a class prints `<class Shibe>`, and two class values
  are equal when they name the same class (`Shibe == Shibe`, but not `Shibe ==
  Corgi`). A class value is always truthy.
- `isa(x, Animal)` is `true` when `x` is an object of `Animal` or of a class that
  inherits from it, at any depth, and `false` for any other value; a module's
  class works too (`isa(x, util.Thing)`). `type(x)` is an object's class name,
  `"Shibe"`, the plain name also for a module's class, so use `isa` when two
  modules each define a class of one name. `type(Shibe)` is `"Class"`.
- A method read as a value (`such f = kabosu.speak`) is a **bound method**: the
  method captured together with the receiver it was read off, so `f(...)` dispatches
  exactly as `kabosu.speak(...)`, checked at run time against the method's
  parameters, a catchable `TypeError` like any indirect call. This holds for object
  methods and for List/Dict methods (`such push = xs.append`). A field always wins
  over a method of the same name, since fields are read first: after `box.speak =
  "x"`, `box.speak` is the field `"x"`. Reading a name that is neither a field nor a
  method is a catchable `AttrError`. `bark`ing a bound method prints `<method
  Shibe.speak>` (or `<method List.append>`); two are equal only when they name the
  same method on the very same instance (`kabosu.speak == kabosu.speak`, but not
  `other.speak`). A bound method is always truthy.
- Fields appear on assignment. `self.name = x` (or `kabosu.name = x` from
  outside) creates the field if it is new. Reading a field that was never set is a
  catchable `AttrError`; reading or setting a field on a non-object is a catchable
  `TypeError`.
- Methods dispatch on the receiver's object at run time, and their argument
  count is checked there too: a wrong count is a catchable `TypeError` and an
  unknown method a catchable `AttrError`. Calling a method counts against the
  1000-call recursion limit, exactly like a function.
- A call `x.name(args)` calls what reading `x.name` gives, so a call and a read
  of one member agree: a field (or a class constant read through the object)
  holding a function is called through its value, and only when there is none
  does the method `name` run. After `self.cb = much n: n + 1`, `s.cb(1)` is `2`,
  and after `s.speak = much: "field"`, `s.speak()` calls the field, not the
  method. `(x.name)(args)` is the same call.
- `self` names the receiver inside a method; it is a local, not a parameter
  you declare.
- Objects compare by identity (two instances are equal only when they are the
  same object) and are always truthy. `bark`ing one prints `<Shibe>` (the class
  name in angle brackets). The two hooks below change both.

### Class constants, display, and equality

```doge
many Point:
    so ORIGIN = "origin"

    such init much x, y:
        self.x = x
        self.y = y
    wow

    such show:
        return "Point({self.x}, {self.y})"
    wow

    such equals much other:
        return isa(other, Point) and self.x == other.x and self.y == other.y
    wow
wow

bark Point(1, 2)                  # Point(1, 2)
bark [Point(1, 2)]                # [Point(1, 2)]
bark Point(1, 2) == Point(1, 2)   # true
bark Point(0, 0) in [Point(0, 0)] # true
bark Point.ORIGIN                 # origin
wow
```

- **Class constants.** `so NAME = value` in a class body, next to its methods,
  binds a constant of the class. Its value is computed once, where the class is
  defined, like a top-level `so`: at program start in a module, and when the
  `many` line is reached in the main script or a REPL entry (a function that reads
  one before that is a catchable `NameError`). The initializer sees the file's top
  level, not the class's other constants: write `Point.ORIGIN`. Like a top-level
  `so`, it may read only what is set by then: a top-level name set below the
  `many` line, or a constant of the same class defined below this one (`so X =
  Point.Y + 1` above `so Y`), is a compile error. Read a constant as
  `Point.ORIGIN`, `self.ORIGIN`, any instance's `p.ORIGIN`, a module's
  `shapes.Square.SIDES`, or a class held in a variable (`such c = Point`, then
  `c.ORIGIN`). A subclass inherits its parent's constants and may define
  its own of the same name, which its instances then read. `Point.NAME` naming no
  constant is a compile error, and so is assigning `self.ORIGIN = …` or
  `Point.ORIGIN = …`; assigning one through any other instance is a catchable
  `AttrError`. A constant holding a function is called through the class or an
  instance, `Point.MAKE(1)`, `c.MAKE(1)`, or `self.MAKE(1)`. Within one class
  chain a name is either a method or a constant, never both. A mutable class-level variable (`such x = …` in a class body) does
  not exist; give each instance a field instead.
- **Display hook `show`.** A method named `show`, taking no parameters, decides how
  an object prints: `bark`, `str()`, interpolation (with or without a format spec),
  display inside a List or Dict, the REPL's echo, and the message of an error
  object raised with `bonk` all call it. It must return a Str, else a catchable
  `TypeError`; an error inside it propagates. An inherited `show` counts. Without
  one, an object prints as `<Shibe>` (an error object as its message).
- **Equality hook `equals`.** A method named `equals`, taking exactly one
  parameter, decides `==`: `a == b` is `a.equals(b)` when `a` is an object whose
  class (or an ancestor) defines `equals`, else `b.equals(a)` when `b` is such an
  object, else identity. `!=` is its negation. It must return a Bool, else a
  catchable `TypeError`. Comparing Lists and Dicts compares their elements the same
  way, and so do List `in`, `count`, `index_of`, and `remove`. Objects are never
  Dict keys or Set elements, so there is no hash hook.
- `show` with parameters, or `equals` with other than one, is a compile error.

### Inheritance

`many Child much Parent:` makes `Child` inherit from `Parent`.

```doge
many Animal:
    such init much name:
        self.name = name
    wow

    such speak:
        return self.name + " makes a sound"
    wow
wow

many Shibe much Animal:
    such speak:
        return self.name + " says bork"
    wow
wow

many Corgi much Shibe:
    such init much name, treats:
        super.init(name)
        self.treats = treats
    wow

    such report:
        return super.speak() + " and has " + str(self.treats) + " treats"
    wow
wow
wow
```

The rules:

- A child inherits every field-setting behaviour and method of its parent (and
  its parent's parent, and so on up the chain). `Shibe` above has no `init` of its
  own, so `Shibe("kabosu")` runs `Animal`'s.
- A method defined in the child **overrides** the one it inherits. Dispatch is by
  the receiver's own class, so `shibe.speak()` runs `Shibe.speak` even when called
  through code that only knows about `Animal`.
- `super.method(args)` calls the version of `method` the parent chain provides,
  skipping the current class's own override, on the method's `self`. It works
  inside a method of a class that has a parent, and inside a function, `much`
  function, or comprehension written in one (a closure keeps the method's `self`,
  so it still works after the method returns), unless that function binds a `self`
  of its own. Some ancestor must define the method, otherwise it is a compile
  error. `super` takes keyword arguments like any call.
- The parent is a class defined in the same file (or a built-in error class), or
  a class of an imported user module, written `module.Class`:
  `many Square much shapes.Shape:`. A parent that names no such class is a compile
  error, and so is an inheritance cycle (a class that is its own ancestor).
- Everything else is unchanged: instances still compare by identity, print as
  `<Child>`, and set fields on first assignment.

## 9. Imports

```doge
so nerd
so hunt

bark nerd.sqrt(16)
bark hunt.test("o", "wow")
wow
```

A `so <name>` import lives at the top of the script (an import nested in a
function or block is a compile error) and binds the module name for the whole
script. `so nerd aka n` binds `n` instead (and `nerd` stays unbound): `n.sqrt(16)`.
A file imports a module once, under one name: importing it again, under another
name or by another route, is a compile error. A module is used by member, like `nerd.sqrt(16)` or `hunt.test("o", "wow")`,
and a member is either a function or a constant (`nerd.pi`). Using the bare module
name as a value, or calling it directly, is a compile error, as is naming an
unknown module or an unknown member.

The built-in modules are listed and documented in
[STDLIB.md](STDLIB.md#modules). There is no `math` module; the math module is `nerd`.
Collection operations are methods on the value (`xs.append(1)`), not a module
([STDLIB.md](STDLIB.md#collection-methods-no-import-needed)).

### Importing other `.doge` files

`so <name>` also loads a user module: the file `<name>.doge` in the same directory
as the importing file ([resolution order](PACKAGING.md#import-resolution-order)).
The same member syntax applies (`utils.square(6)`, `utils.ANSWER`) and a module
function can be taken as a first-class value (`such f = utils.square`).

```doge fragment
# utils.doge: a module defines things only
so ANSWER = 42

such square much x:
    return x * x
wow
wow

# main.doge
so utils

bark utils.square(6)   # 36
bark utils.ANSWER      # 42
wow
```

A module file may contain **only** definitions: functions, constants (`so X =`),
and its own imports. A loose top-level statement (a `bark`, a loop, a bare
expression) is a compile error: importing a module never runs its code, it only
makes its definitions available. A module's constants are evaluated once, at
program start, in dependency order (a module before anything that imports it).
A constant may hold a `much` function (`so TRIPLE = much x: x * 3`), and
`utils.TRIPLE(5)` calls it through its value; calling a constant whose value is a
literal, a comprehension, or an operator's result is a compile error.

A module may import other user modules (and the built-in modules). A circular
import (two files that import each other) is a compile error naming the cycle.
A bare `so nerd` always means the built-in module, even beside a file
`nerd.doge`. A built-in module's name binds only that module: an alias may not be
one (`so utils aka nerd` is a compile error), and a path import whose stem is one
needs an alias, `so "nerd.doge" aka my_nerd`. That is also how a user module stays
importable when a later release adds a built-in module of its name.

#### Importing from another directory

A bare `so <name>` only reaches a sibling file. To import a module that lives
elsewhere, give a **string path**:

```doge fragment
so "lib/shibe_math.doge"

bark shibe_math.square(4)   # 16
wow
```

The path is a plain string (not interpolated), relative to the importing file's
directory, written with `/` separators, and ending in `.doge`; `..` segments may
climb to a parent directory. It binds the file's **stem** as the module name
(`shibe_math` above), and everything else (member access, first-class functions,
constants, classes, the definitions-only rule) works exactly as for a bare
import. The stem must be a plain name (so it can bind) unless the import names
the module with `aka`: `so "lib/shibe-math.doge" aka shibe_math`.

Imports are keyed by the file they resolve to, so two different files that
happen to share a stem are distinct modules (one file cannot bind the same name
twice), while importing one file twice, by two paths or under two names, is the
import-twice error. The
main script is not a module; an import that resolves back to it is a compile
error.

A module may also define objects (`many`). A module class is constructed by
member, exactly like a function call (`utils.Shibe("doge")`) and its methods
and fields work the same as a class defined in the main script. The class itself
can also be taken as a value (`such c = utils.Shibe`); it is the same callable a
bare class name yields, equal to the module's own `Shibe`.

#### Importing a dependency

A script that lives in a **project** (a directory with a `doge.toml`) can import a
declared **dependency** by its alias, with the same bare `so <name>` form:

```doge fragment
# doge.toml
#   [dependencies]
#   greet = { path = "lib/greet" }

so greet

bark greet.hello("doge")
wow
```

A dependency is another project; `so <alias>` binds its entry module, and member
access, first-class functions, constants, and classes all work exactly as for a
local module ([import resolution order](PACKAGING.md#import-resolution-order)).
Dependencies come from a local path or a git repository and are
pinned in `doge.lock`; the manifest format, sources, and lockfile are covered in
[PACKAGING.md](PACKAGING.md).

## 9a. Concurrency

Doge has no concurrency keywords or shared mutable state; parallelism is the
[`pack`](STDLIB.md#pack-threads-and-channels) stdlib module. `pack.zoom(f, args)`
runs `f` on its own thread (a **Pup**) and hands back a handle; `pack.fetch(pup)`
waits for its result or re-raises the error it hit; a **Bowl** (`pack.bowl`/`drop`/
`sniff`/`close`) is a channel pups pass values over. Each pup is its own single-threaded
world: its arguments, captures, and a snapshot of the top-level variables its code
can reach are deep-copied in and its result copied back, so pups never race over shared memory. A
socket sent explicitly to a pup transfers to it; a bowl is shared. Full semantics
are in [STDLIB.md](STDLIB.md#pack-threads-and-channels).

## 10. Complete example

[`examples/tour.doge`](../examples/tour.doge) shows the main forms above in one commented
program, which runs as a test on both engines. [TUTORIAL.md](TUTORIAL.md) builds a small
project step by step.
