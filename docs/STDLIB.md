# Doge Standard Library

Builtins are always in scope; modules are pulled in with `so <name>` at the top of
the script (import syntax and rules: [SYNTAX.md](SYNTAX.md) §9). All of it is
implemented in Rust inside `doge-runtime`.

## Builtins (no import needed)

| Builtin | Meaning |
|---|---|
| `len(x)` | character count of a Str, byte count of a Bytes, element count of a List/Dict/Set/Range |
| `str(x)` | convert to Str (the same display form `bark` prints, an object's through its `show` hook; a Float is the shortest text that reads back as it, see [SYNTAX.md](SYNTAX.md) §3) |
| `int(x)` / `int(text, base)` | convert to Int: a whole number of any size up to the [size limit](SYNTAX.md#3-literals-and-types) from a Str, a Float/Decimal truncated toward zero, a Bool to 0/1. A NaN is a catchable `ValueError` and an infinity a catchable `Overflow`. With a `base` from 2 to 36 (also `base = 16`), `text` (a Str) is read in that base, letters standing for digits past 9 in any case: `int("ff", 16)` is `255`. The base names the digits, so the text has no `0x`, `0o`, or `0b` prefix: `int("0xff", 16)` is a catchable `ValueError` whose hint is `int("ff", 16)`. A base outside 2 to 36 is a catchable `ValueError` |
| `float(x)` | convert to Float; an Int or Decimal past the largest Float (about 1.8e308) is a catchable `Overflow`, never infinity. A Str (surrounding whitespace ignored) reads as an IEEE 754 double: any Int or Float literal (`"42"`, `"2.5e-3"`, `"1E5"`) with an optional sign, or a point with digits on one side only (`"5."`, `".5"`). `"inf"`, `"infinity"`, and `"nan"` (any case, optional sign) are infinity and NaN, a number past the largest Float (`"1e999"`) is infinity, and one too small is `0.0` |
| `dec(x)` | convert to an exact Decimal: a Str/Int exactly, a Float via its shortest decimal form (so `dec(0.1)` is `0.1`, not binary noise), a Decimal unchanged. A Decimal is always finite: `dec` of an infinite Float is a catchable `Overflow`, of a NaN a `ValueError` |
| `char(n)` | the one-character Str for the Unicode code point `n`, the inverse of [`s.code()`](#str-methods): `char(66)` is `"B"`. A surrogate (55296 to 57343) or a number outside 0 to 1114111 is a catchable `ValueError` |
| `bytes(x)` | convert to Bytes: a Str is UTF-8-encoded, a List of Ints (each 0–255) becomes those bytes, a Bytes is returned unchanged |
| `range(n)` / `range(a, b)` / `range(a, b, step)` | a lazy [Range](#ranges) of the Ints `0 … n-1`, or from `a` up to but not including `b`, `step` apart (down when `step` is negative) |
| `gib()` / `gib("prompt")` | read one line from standard input as a Str, or `none` at end of input |
| `set()` / `set(items)` | a new Set: empty, or the distinct elements of anything a `for` loop walks (a List, Str, Dict's keys, Set, Range, or Bytes), in first-seen order. An element that is not a [key type](#set-methods) is a catchable `TypeError` |
| `list()` / `list(items)` | a new List: empty, or every element of anything a `for` loop walks, in order: `list(range(3))` is `[0, 1, 2]` |
| `type(x)` | the type name as a Str, the one error messages use: `"Int"`, `"Float"`, `"Decimal"`, `"Str"`, `"Bytes"`, `"Bool"`, `"None"`, `"List"`, `"Dict"`, `"Set"`, `"Range"`, `"Function"`, `"Class"`, `"Method"`, `"Socket"`, `"Pup"`, `"Bowl"`; for an object, its class name (`"Shibe"`, also for a class from a module), so a caught error's is its class: `"KeyError"`, `"DogMissing"` |
| `isa(x, Class)` | `true` when `x` is an object of `Class` or of a class inheriting from it at any depth, `false` for every other value. A caught error is an object too: `isa(err, KeyError)`, `isa(err, Error)` for every error. A second argument that is not a class is a catchable `TypeError` (a compile error when it is a literal or a function's name); built-in types are tested by name: `type(x) == "Int"` |
| `sorted(items)` / `sorted(items, key = f, reverse = true)` | a new List of the elements in [`xs.sort`](#list-methods) order: by `f(element)` when `key` is given, descending (keeping equal elements in their order) when `reverse` is `true` |
| `sum(items)` | the numbers added in order, starting from `0`, so `sum([])` is `0` and the result has the type `+` gives. A Str element is a catchable `TypeError` whose hint is `parts.join("")` |
| `min(items)` / `min(items, key = f)` | the first smallest element in [`xs.sort`](#list-methods) order (by `f(element)` with a `key`), so a NaN is the smallest only when every element is one. An empty argument is a catchable `ValueError` |
| `max(items)` / `max(items, key = f)` | the first largest element in sort order, so a NaN, which sorts last, is the largest. An empty argument is a catchable `ValueError` |
| `enumerate(items)` / `enumerate(items, start = 1)` | a List of `[index, element]` pairs, counting from `start` (`0` when omitted) |
| `zip(xs, ys, …)` | a List of Lists: the first elements of each argument, then the second, and so on, stopping at the end of the shortest. `zip(xs, xs[1:])` pairs neighbours; `zip()` is `[]` |

A Str given to `int`, `float`, or `dec` may have surrounding whitespace and `_`
between two digits (`int("1_000_000")`, `float("1_000.5")`); a `_` anywhere else
makes it unreadable, a catchable `ValueError`.

Every builtin that takes `items` walks it the way a `for` loop does: a List's
elements, a Str's characters, a Dict's keys, a Set's or Range's elements, a
Bytes' Ints. Anything else is a catchable `TypeError`. A builtin's optional
parameters (`key`, `reverse`, `start`, `base`, `prompt`, `items` of `set` and
`list`) may be passed by name (`sorted(xs, reverse = true)`); its required ones,
and every argument of `range` and `zip`, are passed by position. A call by name
is checked when the program compiles, and a call through a value (`such s =
sorted`) when it runs.

#### Error classes

`Error` and the built-in error kinds are classes in scope everywhere, like
builtins: `Error`, `TypeError`, `DivisionByZero`, `Overflow`, `IndexOutOfBounds`,
`KeyError`, `ValueError`, `IOError`, `AttrError`, `Bonk`, `AssertError`,
`RecursionLimit`, `NameError`. Each kind inherits `Error`. `Error(message)`
builds one whose message is `message`'s display form, or the class name when
`message` is left out or `none`; every kind constructs the same way
(`ValueError("bad input")`), and `many Name much Error:` makes a user error class
whose `init` calls `super.init(message)`. An error object's attributes are in
[SYNTAX.md](SYNTAX.md) §7. Like a builtin, a class name can be shadowed: a
binding of one of these names (a class, function, variable, or parameter) means
that binding in its whole scope, with warning W0303, while runtime errors still
raise the built-in class.

#### Ranges

`range(...)` makes a **Range**, type `"Range"`: its Ints are made as they are
walked, so `range(0, 2**62)` costs nothing until something walks it. A Range
works with `for`, `len`, `in` (answered by arithmetic, without walking), indexing
(`r[-1]`), and slicing, which gives another Range (`range(10)[::2]` is
`range(0, 10, 2)`), and with every builtin that takes `items`. It has no methods
and cannot be changed. It prints as `range(0, 10)`, with the step when it is not 1
(`range(0, 10, 3)`). Two Ranges are equal when they make the same Ints; a Range
never equals a List, so write `list(range(3))` where a List is needed.

Bounds and step must be Ints within 64 bits: a Float is a catchable `TypeError`,
a bound or step outside 64 bits or a zero step a catchable `ValueError`. Making a
List of a Range too long to fit in memory (`list(range(0, 2**62))`) is a catchable
`Overflow`, raised before any Int is built.

`gib` reads a single line of user input. An optional prompt (which must be a Str)
is printed first, without a trailing newline, so the user types on the same line;
`gib()` with no prompt just reads. The returned Str has its trailing newline
stripped, and at end of input (Ctrl-D, or a closed pipe) `gib` returns `none`:

```doge
such name = gib("who is a good dog? ")
bark "much hello {name}"
wow
```

A line that is not UTF-8 text is a catchable `IOError` naming the first bad byte
(`could not read input: it is not valid UTF-8 text (byte 1 is not part of a character)`);
the line is used up, so the next `gib` reads the line after it.

Ctrl-C ends a program at once, even one waiting in `gib` (exit status 130 on
Unix). In the REPL, where Ctrl-C stops the snippet instead, a `gib` or
`env.slurp` waiting on standard input stops at once too: the read it started
cannot be taken back, so the line it was waiting for goes to the next `gib`, or
is the REPL's next entry.

## Collection methods (no import needed)

Lists, Dicts, Sets, Bytes, and Strs carry their own methods, called on the value
with `.` and no import, like a field access that runs. A method on a value that has
none, or an unknown method name, is a catchable `AttrError`, and a wrong argument
count a catchable `TypeError`. A List, Dict, or Set method read without a call
(`such push = xs.append`) is a bound method: a first-class value that runs the
method on that same collection ([SYNTAX.md](SYNTAX.md#8-objects)). Bytes and Str
methods are only ever called directly. A parameter shown as `name = value` is
optional, with that default; pass optional ones by position or by name
(`xs.sort(reverse = true)`, `s.pad_start(3, fill = "0")`). Required ones go by
position only: `xs.index_of(item = 1)` is a catchable `TypeError`
(`List.index_of takes item by position, not by keyword`), as is a keyword that
names no parameter.

```doge
such xs = [3, 1, 2]
xs.append(4)          # [3, 1, 2, 4]
xs.sort()             # [1, 2, 3, 4]
bark xs.pop()         # 4
wow
```

### List methods

| Method | Returns | Meaning |
|---|---|---|
| `append(item)` | `none` | add `item` to the end |
| `pop(index = -1)` | the element | remove and return the element at `index`, the last by default; a negative `index` counts from the end. An index past either end, or any `pop` on an empty List, is a catchable `IndexOutOfBounds` |
| `insert(i, item)` | `none` | insert before index `i`; `i` may be negative (from the end) and `i == len()` appends |
| `remove(item)` | `none` | remove the first element equal to `item` (not found is a catchable `ValueError`) |
| `index_of(item)` / `index_of(item, start)` | `Int` or `none` | index of the first element equal to `item` at or after `start` (default 0), or `none` when absent; see [Searching](#searching) |
| `contains(item)` | `Bool` | whether any element equals `item` |
| `sort(key = none, reverse = false)` | `none` | sort in place, stably; see [Sorting](#sorting) |
| `reverse()` | `none` | reverse in place |
| `clear()` | `none` | remove every element |
| `join(sep = "")` | `Str` | the items, each a Str, joined with `sep` between them (default `""`); any other item is a catchable `TypeError` |
| `extend(items)` | `none` | append every element of anything a `for` loop walks; `xs.extend(xs)` doubles `xs` |
| `copy()` | `List` | a shallow copy: a new List holding the same elements |
| `count(item)` | `Int` | how many elements equal `item` |

`append`, `insert`, `remove`, `sort`, `reverse`, `clear`, and `extend` change the
list in place and give back `none`.

#### Searching

Every search is spelled `index_of(needle, start)` on a List, a Str, and a Bytes,
and gives the position as an Int, or `none` when the needle is absent. A `none`
misused as an index is a catchable `TypeError`, where `-1` would quietly read the
last item. `start` (default 0) is where the search begins, and a negative `start`
counts from the end, like an index. An empty Str or Bytes needle is found at
`start` itself, unless `start` is past the end. Removing something absent
(`remove`) is a catchable `ValueError` on a List and `KeyError` on a Set, since
that is a mistake rather than a question.

```doge
bark [3, 1, 3].index_of(3, 1)        # 2
bark "much wow".index_of("bork")     # none
such at = "kabosu".index_of("bos")
if at != none:
    bark "kabosu"[at:]               # bosu
wow
```

#### Sorting

`xs.sort()` orders the elements themselves; `xs.sort(key)` calls the function
value `key` (a `such` function, a nested function, a module function, a builtin,
or a bound method) once per element and orders the elements by what it returns.
The sort is stable: elements with equal keys keep their original order. For
descending order pass `reverse = true` (`xs.sort(reverse = true)`, or
`xs.sort(key, reverse = true)`): the order flips but elements with equal keys still keep
their original order, unlike sorting and then calling `xs.reverse()`. `reverse`
must be a Bool.

Keys (or the elements, without a key) must be all numbers, all Strs, all Bytes,
or all Lists. Numbers sort by exact value across Int, Float, and Decimal, the order
`<` gives them ([SYNTAX.md](SYNTAX.md#31-equality-and-ordering)). A NaN has no
order, so every NaN sorts after all the other numbers. Strs and Bytes sort lexicographically. Lists compare item by
item: first items, then second items, and so on; a List that is a prefix of a
longer one sorts first, and nested Lists compare the same way. Items at the same
position follow the same rules. Anything else (a Str beside an Int, a Dict, a
Bool, `none`) is a catchable `TypeError` naming what was found and
where; an error raised inside `key` propagates unchanged. The list is sorted from
a snapshot taken before the first `key` call, so if `key` changes the list, those
changes are replaced by the sorted elements.

`<`, `<=`, `>`, and `>=` on two Lists follow this same order, so `a < b` exactly
when `sort` would put `a` first: `[1, 2] < [1, 3]` and `[1] < [1, 0]` are `true`,
and a NaN inside a List sorts after every number. A pair of Lists `sort` would
reject (`[1] < ["a"]`) is the same catchable `TypeError`.

```doge fragment
such by_date_then_amount much p:
    return [p["date"], p["amount"]]
wow
payments.sort(by_date_then_amount, reverse = true)   # newest first, ties kept

such pairs = [[2, "b"], [1, "z"], [1]]
pairs.sort()                         # [[1], [1, "z"], [2, "b"]]
```

### Dict methods

| Method | Returns | Meaning |
|---|---|---|
| `keys()` | `List` | the keys, in insertion order |
| `values()` | `List` | the values, in insertion order |
| `items()` | `List` | one `[key, value]` List per entry, in insertion order |
| `has(key)` | `Bool` | whether `key` is present |
| `get(key, default = none)` | the value | the value for `key`, or `default` when it is absent |
| `pop(key)` / `pop(key, default)` | the value | remove `key` and return its value; an absent key returns `default`, or without one is a catchable `KeyError` |
| `copy()` | `Dict` | a shallow copy: a new Dict holding the same entries |
| `update(other)` | `none` | copy every entry of the Dict `other` in; a key already present keeps its position and takes the new value |
| `clear()` | `none` | remove every entry |
| `remove(key)` | the value | the same as `pop(key)`. Deprecated (warning `W0801` the first time it runs): write `pop(key)` |

Dicts are **insertion-ordered**: `keys()`, `values()`, `items()`, and printing a
dict all follow the order keys were first inserted. Assigning to an existing key
updates its value but keeps its original position.

A key may be an Int, a Str, a Bool, or `none` (the **key types**); `true` and `1`
are different keys, as `true == 1` is `false`. Any other key (a Float, a List)
is a catchable `TypeError` wherever it is used: in a literal, `d[k]`, `d[k] = v`,
`k in d`, or a method. A Float is left out because `1 == 1.0`, so a Float key would
either alias the Int key or disagree with `==`; convert it first with `int(x)` or
`str(x)`.

### Set methods

A Set holds distinct elements, each one of the key types (Int, Str, Bool,
`none`). Write one as `{1, 2}` or build one with `set(items)`; `{}` is an empty
Dict, so an empty Set is `set()`, which is also how one prints. A Set keeps the
order elements were first added, for printing and `for`, but `==` ignores order:
`{1, 2} == {2, 1}`. `len(s)`, `x in s` (constant time), and `for x in s` work, and
an empty Set is falsy. A Set has no positions, so `s[0]` and slicing are a
catchable `TypeError`. To put one in order, copy it into a List and sort that:
`such xs = []`, `xs.extend(s)`, `xs.sort()`.

| Method | Returns | Meaning |
|---|---|---|
| `add(x)` | `none` | add `x`; nothing happens when it is already there |
| `remove(x)` | `none` | remove `x`; an absent `x` is a catchable `KeyError` |
| `clear()` | `none` | remove every element |
| `copy()` | `Set` | a shallow copy |
| `is_subset(other)` | `Bool` | whether every element is also in the Set `other`; for a superset, swap the two |

The operators on two Sets are `a | b` (union: every element of either), `a & b`
(intersection: the elements in both), `a - b` (difference: the elements of `a` not
in `b`), and `a ^ b` (symmetric difference: the elements in exactly one).
Each operator builds a new Set, in `a`'s order and then `b`'s new elements, and
needs a Set on both sides (`s | [1]` is a catchable `TypeError`; write
`s | set([1])`). `s |= t` rebinds `s` to the new Set, like every augmented
assignment. `json.emit` and `dson.emit` refuse a Set (neither format has sets).

### Bytes methods

`Bytes` is raw binary data, the byte-based counterpart of the char-based `Str`,
for data that is not text (file contents, hashes, binary formats). Build one with
`bytes(x)`; there is no literal. It is immutable, like `Str`.

Where `Str` operations count characters, `Bytes` operations count bytes: `len(b)`
is the byte count and `b[i]` is an `Int` 0–255. Iterating a `Bytes` yields those
Ints, `int in b` tests byte membership (and `bytes in b` a contiguous sub-slice),
`b + b` concatenates, slicing yields a `Bytes`, and `==`/ordering compare
byte-wise. Printing (and `str(b)`) shows the `b"..."` form: printable ASCII
literally, other bytes as `\xNN`.

| Method | Returns | Meaning |
|---|---|---|
| `hex()` | `Str` | the bytes as lowercase hexadecimal (`bytes("hi").hex()` is `"6869"`) |
| `b64()` | `Str` | the bytes as standard base64 (RFC 4648, with padding; `bytes("hi").b64()` is `"aGk="`) |
| `b64url()` | `Str` | the bytes as URL-safe base64 (RFC 4648 §5: `-` and `_` for `+` and `/`, no padding), the form tokens in URLs and JWTs use (`bytes([251, 255]).b64url()` is `"-_8"`) |
| `decode()` | `Str` | the bytes decoded as UTF-8 text; invalid UTF-8 is a catchable `ValueError` |
| `index_of(needle)` / `index_of(needle, start)` | `Int` or `none` | byte offset of the first `needle` (a `Bytes`) at or after `start` (default 0), or `none` when absent, for locating a boundary in a raw byte stream without decoding it; see [Searching](#searching) |
| `split(sep)` | `List` | the pieces (each a `Bytes`) between every non-overlapping `sep`, empty pieces kept; splitting on an empty `sep` is a catchable `ValueError` |
| `contains(needle)` | `Bool` | whether `needle` (a `Bytes`) occurs as a contiguous sub-slice |

The reverse, turning encoded text back into `Bytes`, is a pair of [Str methods](#str-methods).

```doge
such raw = bytes("hi")         # b"hi"
bark len(raw)                  # 2
bark raw.hex()                 # 6869
bark raw.b64()                 # aGk=
bark raw.decode()              # hi
bark "aGk=".from_b64() == raw  # true
bark "6869".from_hex() == raw  # true

such body = bytes("--X--body--X--")
bark body.index_of(bytes("--X--")) # 0
bark body.contains(bytes("body"))  # true
bark len(body.split(bytes("--X--"))) # 3
wow
```

### Str methods

A `Str` carries its text operations as methods, so they chain
(`line.trim().split(",")`) and need no import. Offsets and widths count
characters, like indexing and `len`. An argument of the wrong type is a catchable
`TypeError`. There is no `contains`: `sub in s` tests for a substring.

| Method | Returns | Meaning |
|---|---|---|
| `split()` / `split(sep)` | `List` | with no `sep`, the pieces between runs of whitespace, none empty; with a `sep`, the pieces between every `sep`, empty ones kept. An empty `sep` is a catchable `ValueError` |
| `lines()` | `List` | the lines, split on `\n` and `\r\n`; a final line ending adds no empty line |
| `trim()` / `trim_start()` / `trim_end()` | `Str` | whitespace removed from both ends / the start / the end |
| `starts_with(prefix)` / `ends_with(suffix)` | `Bool` | whether the Str begins / ends with that text |
| `index_of(sub)` / `index_of(sub, start)` | `Int` or `none` | the character offset of the first `sub` at or after `start` (default 0), or `none` when absent; see [Searching](#searching) |
| `count(sub)` | `Int` | how many times `sub` occurs, not overlapping. An empty `sub` is a catchable `ValueError` |
| `replace(old, new)` | `Str` | every `old` replaced by `new`. An empty `old` is a catchable `ValueError` |
| `upper()` / `lower()` | `Str` | every letter uppercased / lowercased, by Unicode rules (`"straße".upper()` is `"STRASSE"`) |
| `pad_start(width)` / `pad_start(width, fill)` | `Str` | `fill` (default a space) added before the text until it is `width` characters wide |
| `pad_end(width)` / `pad_end(width, fill)` | `Str` | the same, added after the text |
| `center(width)` / `center(width, fill)` | `Str` | the same, split around the text, the odd one after it. For all three, a Str already `width` wide comes back unchanged, and a `fill` that is not one character is a catchable `ValueError` |
| `code()` | `Int` | the Unicode code point of a one-character Str (`"A".code()` is `65`); any other length is a catchable `ValueError`. [`char(n)`](#builtins-no-import-needed) is the inverse |
| `is_digit()` | `Bool` | `true` when the Str is not empty and every character is an ASCII digit `0` to `9`, exactly what `int()` reads |
| `is_alpha()` / `is_alnum()` / `is_space()` | `Bool` | `true` when the Str is not empty and every character is a Unicode letter / letter or digit / whitespace |
| `is_upper()` / `is_lower()` | `Bool` | `true` when the Str is not empty and every character is an uppercase / lowercase letter (`"WOW!".is_upper()` is `false`) |
| `from_b64()` | `Bytes` | decode a standard base64 `Str`, padding included; malformed input is a catchable `ValueError` |
| `from_b64url()` | `Bytes` | decode a URL-safe base64 `Str`, with or without its padding; malformed input is a catchable `ValueError` |
| `from_hex()` | `Bytes` | decode a hex `Str` (upper- or lowercase); malformed input is a catchable `ValueError` |

The base64 decoders accept only the canonical encoding (RFC 4648 §3.5): a stray
character, wrong padding, or nonzero bits past the last byte (`"aGl="` for
`"aGk="`) is a catchable `ValueError`, so every Bytes has exactly one encoding that
decodes to it.

```doge
such line = "  kabosu, cheems,walter  "
such names = []
for name in line.trim().split(","):
    names.append(name.trim())
bark names                          # ["kabosu", "cheems", "walter"]
bark names.join(" & ").upper()      # KABOSU & CHEEMS & WALTER
bark "kabosu.doge".ends_with(".doge") # true
bark "7".pad_start(3, "0")          # 007
bark "{"A".code()} {char(66)}"      # 65 B
bark "2024".is_digit()              # true
wow
```

### Decimal

`Decimal` is exact base-10 arithmetic, the companion to `Float` for money and any
calculation that must be exact rather than the nearest binary approximation. Build
one with `dec(x)`; there is no literal. It has no methods (operators do the work).

A `Decimal` is exact and arbitrary precision, up to the
[size limit](SYNTAX.md#3-literals-and-types) every number shares. A result past it, or
a `dec(...)` of a Str past it, is a catchable `Overflow` raised before anything is
computed. It participates in the ordinary operators, with two rules
that keep exactness honest:

- **Int and Decimal mix** (both are exact), promoting to `Decimal`: `1 + dec("0.5")`
  is `dec("1.5")`.
- **Float and Decimal do not mix** in arithmetic: silently folding an inexact
  `Float` into an exact `Decimal` would corrupt it, so it is a catchable `TypeError`.
  Convert one side first (`dec(x)` or `float(x)`). Comparison still works across all
  three numeric types.

`Decimal / Decimal` is a `Decimal`: exact when the quotient ends within 100
significant digits, otherwise rounded to 100 significant digits (all of the whole part
when that is longer), half to even, so `dec("1") / dec("3")` is `0.333…3` with 100
threes. `//` and `%` are exact at any size and follow the same floor/modulo rules as
Ints (the remainder takes the divisor's sign), and `Decimal ** <non-negative Int>` stays an exact Decimal.
Each result's scale (its digits after the point) follows the per-operation rules in
[SYNTAX.md](SYNTAX.md#3-literals-and-types), so `dec("2.50") * 1` is `2.50` and
`dec("1.00") ** 2` is `1.0000`. Printing keeps the value's
own scale (`dec("0.10")` shows `0.10`, a zero `dec("0.00")` shows `0.00`), switching to
scientific notation only far from 1 ([SYNTAX.md](SYNTAX.md#3-literals-and-types): `1e-7`,
`1.5e30`), while equality is by value (`dec("0.10") ==
dec("0.1")`). `int(d)` truncates toward zero; `float(d)` rounds to the nearest Float.

```doge
bark dec("0.1") + dec("0.2")   # 0.3      (Float 0.1 + 0.2 is 0.30000000000000004)
such price = dec("19.99")
bark price * 3                 # 59.97
bark dec("1") / dec("4")       # 0.25
bark dec("0.10") == dec("0.1") # true
wow
```

`dec` and `json`/`dson`: `json.emit` writes a Decimal as a bare JSON number, the digits it
prints (JSON has no decimal type, so a plain `json.parse` reads it back as a Float, and
`json.parse(text, {"numbers": "decimal"})` reads it back exactly). `dson` numbers
are octal and so have no faithful Decimal form; `dson.emit` of a Decimal is a
catchable `TypeError`, like any other unserializable value.

## Modules

| Module | Members |
|---|---|
| `nerd` | `abs`, `sqrt`, `floor`, `ceil`, `round`, `min` and `max` (deprecated), `pow`, `log`, `exp`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `isnan`, `isinf`; constants `pi`, `e`, `inf`, `nan` |
| `strings` | `beeg`, `smoll`, `trim`, `split`, `join`, `contains`, `index`, `replace`: deprecated, replaced by [Str methods](#str-methods) |
| `hunt` | `test`, `find`, `find_all`, `groups`, `replace`: regular-expression matching |
| `fetch` | `read`, `write`, `append`, `read_bytes`, `write_bytes`, `exists`, `delete`, `list`, `make_dir`, `remove_dir`, `rename`, `copy`, `stat`, `join`, `basename`, `ext`: files, directories, metadata, and path helpers |
| `env` | `args`, `get`, `exit`, `whine`, `slurp`: command-line arguments, environment variables, the exit code, stderr, and all of stdin |
| `howl` | `listen`, `connect`, `accept`, `port`, `peer`, `send`, `send_bytes`, `recv`, `recv_bytes`, `recv_line`, `set_timeout`, `close`, `get`, `post`, `request`: TCP sockets and an HTTP(S) client |
| `json` | `parse`, `emit`: JSON to and from Doge values |
| `dson` | `parse`, `emit`: DSON (Doge Serialized Object Notation) to and from Doge values |
| `nap` | `now`, `mono`, `rest`, `stamp`, `offset`, `parse`: clocks, sleep, UTC timestamps, and local time in IANA zones |
| `pack` | `zoom`, `fetch`, `bowl`, `drop`, `sniff`, `close`: threads (pups) and channels (bowls) |
| `chase` | `run`: run an external program and capture its output |
| `roll` | `seed`, `int`, `float`, `choice`, `shuffle`, `sample`: random numbers and sampling |
| `crypto` | `sha256`, `sha512`, `hmac_sha256`, `token`, `same`, `hash_password`, `verify_password`: hashing, HMAC, secure random bytes, constant-time compare, and password storage |

A member is either a function, like `nerd.sqrt(16)` or `hunt.test("o", "wow")`, or a
constant (`nerd.pi`). Arity and unknown-member errors are caught at compile time
from a module table in the compiler that mirrors the runtime. A function's required
parameters are passed by position and its optional one by position or by name, the
name its table row shows: `nerd.round(x, digits = 2)`, `json.parse(text, opts = …)`.

### `nerd`: math

Numeric helpers over Int, Float, and Decimal (there is no `math` module). A
non-number argument is a catchable `TypeError`, and an Int or Decimal past the
largest Float given to a Float function (`sqrt`, `exp`, the trigonometry) is a
catchable `Overflow`. Floats follow IEEE 754: a result too large for a Float is
`inf` (`nerd.exp(1000)`) and a NaN argument gives NaN. An argument where the
function has no real value, its *domain error*, is a catchable `ValueError` that
names the domain: `sqrt` of a negative, `log` of 0 or a negative, `asin`/`acos`
outside -1 to 1, and `sin`/`cos`/`tan` of an infinity.

| Member | Returns | Meaning |
|---|---|---|
| `abs(x)` | same type as `x` | the magnitude; an Int stays an arbitrary-precision Int |
| `sqrt(x)` | `Float` | the square root; a negative `x`, `-inf` included, is a catchable `ValueError` (NaN gives NaN) |
| `floor(x)` / `ceil(x)` / `round(x)` | `Int` | round down, up, or half away from zero; an Int passes through, a Decimal rounds exactly. As for `int()`, a NaN is a catchable `ValueError` and an infinity a catchable `Overflow` |
| `round(x, digits)` | same type as `x` | half away from zero to `digits` places after the point, or before it when `digits` is negative (`nerd.round(1234, -2)` is `1200`). A Float rounds its shortest decimal form, the digits `bark` shows, so `nerd.round(2.675, 2)` is `2.68` and agrees with `dec`; a NaN or infinity passes through. A Decimal rounds exactly, to `digits` places when it has more, so `nerd.round(dec("0.0001"), 2)` is `0.00`. `digits` must be an Int, else a catchable `TypeError` |
| `min(a, b)` / `max(a, b)` | the winner, unchanged | **deprecated**, a compile warning that rewrites the call to the builtin [`min([a, b])`/`max([a, b])`](#builtins-no-import-needed). Until removed: the smaller or larger number, keeping its own type; a tie returns `a`, except that `-0.0` counts as below `0` (IEEE 754 `minimum`/`maximum`), and a NaN on either side gives NaN, where the builtins order a NaN as sorting does |
| `pow(base, exp)` | like `**` | the `**` operator as a function: Int to a non-negative Int stays an Int, Decimal to an Int stays exact, any other mix is a Float |
| `log(x)` / `log(x, base)` | `Float` | the natural logarithm, or the logarithm in `base` (above 0 and not 1); bases 2 and 10 are exact on their powers (`nerd.log(1000, 10)` is `3.0`), and an Int past the largest Float still has a logarithm |
| `exp(x)` | `Float` | e to the power `x` |
| `sin(x)` / `cos(x)` / `tan(x)` | `Float` | the trigonometric functions of `x` radians |
| `asin(x)` / `acos(x)` / `atan(x)` | `Float` | their inverses, in radians |
| `atan2(y, x)` | `Float` | the angle of the point (`x`, `y`) from the positive x axis, from -π to π; defined for every pair |
| `isnan(x)` / `isinf(x)` | `Bool` | whether `x` is NaN, or an infinity; an Int or Decimal is neither |
| `pi` / `e` | `Float` | the constants π and e |
| `inf` / `nan` | `Float` | positive infinity and NaN |

```doge
so nerd

bark nerd.sqrt(16)      # 4.0
bark nerd.round(2.5)    # 3
bark nerd.round(2.675, 2)   # 2.68
bark nerd.pow(2, 100)   # 1267650600228229401496703205376
bark nerd.log(1024, 2)  # 10.0
bark nerd.isnan(nerd.nan)   # true
wow
```

### `strings`: text helpers (deprecated)

Every member of `strings` is deprecated and will be removed in the next release:
text operations are [Str methods](#str-methods), and joining is
[`List.join`](#list-methods). Each call still runs, and `doge check`
warns about it (`W0602`) with the call rewritten to its replacement, which an
editor can apply. Once no call is left, delete `so strings`.

| Member | Returns | Meaning |
|---|---|---|
| `beeg(s)` | `Str` | every letter uppercased. Deprecated: write `s.upper()` |
| `smoll(s)` | `Str` | every letter lowercased. Deprecated: write `s.lower()` |
| `trim(s)` | `Str` | whitespace removed from both ends. Deprecated: write `s.trim()` |
| `split(s, sep)` | `List` | the pieces between each `sep`, empty ones kept. Deprecated: write `s.split(sep)` |
| `join(parts, sep)` | `Str` | the Strs in `parts` joined with `sep`. Deprecated: write `parts.join(sep)` |
| `contains(s, sub)` | `Bool` | whether `sub` occurs in `s`. Deprecated: write `sub in s` |
| `index(s, sub)` | `Int` | the character offset of the first `sub`, or `-1` when absent. Deprecated: write `s.index_of(sub)`, which gives `none` rather than `-1`, and check any comparison with `-1` by hand |
| `replace(s, old, new)` | `Str` | every `old` replaced by `new`. Deprecated: write `s.replace(old, new)` |

### `hunt`: regular expressions

Pattern matching over a Str: the dog hunts a pattern through the text. Every member
takes the pattern as its first argument and the text to search as its second; both
must be a Str, or it is a catchable `TypeError`. An invalid pattern is a catchable
`ValueError` (`err.type == "ValueError"`), never a crash; its message names the
problem and the character it starts at (counting from 1),
`the pattern "ab(cd" is not valid: a group opened with ( is never closed at character 3`,
and an uncaught one adds a fix: `such fix: add the missing )`.
Matches come back as the matching *substrings*, so character indexing is never a
concern. Each thread keeps its 128 most recently used patterns compiled, so a
pattern used in a loop is compiled once.

| Member | Returns | Meaning |
|---|---|---|
| `test(pat, text)` | `Bool` | whether `pat` matches anywhere in `text` |
| `find(pat, text)` | `Str` or `none` | the first substring that matches, or `none` when there is no match |
| `find_all(pat, text)` | `List` of `Str` | every non-overlapping match, in order (an empty List when none) |
| `groups(pat, text)` | `List` or `none` | the capture groups of the first match, group 0 (the whole match) first; a group that did not participate is `none`. `none` overall when `pat` does not match |
| `replace(pat, text, repl)` | `Str` | every match replaced by `repl`, which may reference groups as `$1`, `$name`, `${1}` or `${name}` (`$$` is a literal `$`) |

The pattern syntax is the standard one (character classes `[0-9]`, anchors `^`/`$`,
quantifiers `*`/`+`/`?`, groups `(...)`, alternation `|`); the engine matches in
linear time, so no pattern can hang the program. A backslash escape like `\d` or
`\w` must be written `\\d` / `\\w` in a Doge string literal, since a bare backslash
starts a string escape ([SYNTAX.md](SYNTAX.md#3-literals-and-types) lists them), or in a raw
string, `r"\d+"`; the character classes `[0-9]`, `[a-z]` and the like need no
backslash and read fine.

In a `replace` replacement, `$` takes the longest run of letters, digits, and `_`
after it as the group, so `$1x` names a group called `1x`. A reference to a group
the pattern does not have is a catchable `ValueError` whose fix shows the braced
form (`${1}x` puts `x` right after group 1; in a Doge string literal the brace is
escaped, `"$\{1}x"`), never a silently empty insert.

```doge
so hunt

bark hunt.test("^woof", "woof woof")           # true
bark hunt.find("[0-9]+", "order 42 now")       # 42
bark hunt.find_all("[0-9]+", "1 22 333")       # ["1", "22", "333"]
bark hunt.groups("(\\w+)@(\\w+)", "doge@shibe") # ["doge@shibe", "doge", "shibe"]
bark hunt.replace("[0-9]+", "a1b22c", "#")     # a#b#c

# A no-match lookup is `none`, and a bad pattern a catchable `ValueError`.
bark hunt.find("nope", "text")                 # none
pls
    hunt.find("[", "text")
oh no err!
    bark err.type                              # ValueError
wow
```

### `fetch`: file I/O

Paths and text are Str, binary data `Bytes`; another type is a `TypeError`, a NUL
in a path a `ValueError`. Every OS failure is a catchable `IOError` in the
operating system's own words (`cannot read notes.txt: No such file or directory`);
`read` of bytes that are not text names the first bad one (use `read_bytes`).

| Member | Returns | Meaning |
|---|---|---|
| `read(path)` | `Str` | the whole file as text (missing file or non-text bytes are an `IOError`) |
| `write(path, text)` | `none` | replace the file's contents with `text` atomically, creating it if needed |
| `append(path, text)` | `none` | add `text` to the end of the file, creating it if needed |
| `read_bytes(path)` | `Bytes` | the whole file as raw bytes, for binary data (a missing file is an `IOError`) |
| `write_bytes(path, bytes)` | `none` | replace the file's contents with raw `bytes` atomically, creating it if needed |
| `exists(path)` | `Bool` | whether anything exists at `path` |
| `delete(path)` | `none` | remove the file (a missing file is an `IOError`) |
| `list(path)` | `List` of `Str` | the entry names in a directory, sorted (a missing path or non-directory is an `IOError`) |
| `make_dir(path)` | `none` | create the directory and any missing parents; already existing is not an error |
| `remove_dir(path)` | `none` | remove the directory and everything inside it (a missing path is an `IOError`) |
| `rename(from, to)` | `none` | move or rename a file or directory, replacing `to` if it exists |
| `copy(from, to)` | `none` | copy a file's contents to `to`, creating or replacing it |
| `stat(path)` | `Dict` | metadata about `path` (a missing path is an `IOError`) |
| `join(a, b)` | `Str` | join two path segments with `/` (an absolute `b` replaces `a`) |
| `basename(path)` | `Str` | the final component of a path (`"a/b/c.txt"` → `"c.txt"`) |
| `ext(path)` | `Str` | the extension including the leading dot (`"c.txt"` → `".txt"`), or `""` when none |

`write` and `write_bytes` are atomic: the data goes to a new file in the same
directory, is flushed to disk, then renamed over the target, so a reader or a crash
sees the old contents or the new, never half a file. A symlink is followed, an
existing file keeps its permissions, a read-only one is an `IOError`, and the
directory must let you create files. `append` adds in place. `list` raises an
`IOError` naming (with `\xNN` escapes) an entry whose name is not UTF-8, since no
Str could name it to open it.

`stat` returns a Dict with three keys: `size` (an `Int` byte count), `modified`
(a `Float` of Unix seconds, negative before the epoch), and `is_dir` (a `Bool`).
`join`, `basename`, and `ext` never touch the filesystem: they are pure string
operations on the path, so they only ever raise a `TypeError`, never an `IOError`.

```doge
so fetch
fetch.write("notes.txt", "much wow")
fetch.append("notes.txt", "\nsuch file")
bark fetch.read("notes.txt")

fetch.make_dir("logs")
bark fetch.stat("notes.txt")["size"]
bark fetch.join("logs", "run.txt")
fetch.remove_dir("logs")
wow
```

### `env`: arguments and environment

| Member | Returns | Meaning |
|---|---|---|
| `args()` | `List` of `Str` | the script's command-line arguments, excluding the program name |
| `get(name)` | `Str` or `none` | the value of environment variable `name`, or `none` when it is unset |
| `exit()` / `exit(code)` | never returns | end the program now with exit code `code` (`0` when omitted) |
| `whine(x)` | `none` | write `x` as `bark` shows it, and a newline, to standard error |
| `slurp()` | `Str` | all the standard input `gib` has not read, as one Str; `""` at the end of input |

`env.args()` reflects the arguments after the script when run with
`doge bark script.doge alpha beta` (`["alpha", "beta"]`), or the arguments to a
standalone `doge build` binary. `env.get(name)` needs a Str name; an unset
variable reads back as `none`. A name no variable can have (empty, or holding `=`
or a NUL) and a value that is not UTF-8 text are catchable `ValueError`s, never a
`none` that would read as unset.

`env.exit(code)` writes out everything printed so far, then ends the whole
program, from a pup too, with `code`, an Int from 0 to 255; anything else is a
catchable `ValueError` (outside 0 to 255) or `TypeError` (not an Int). `pls`
cannot catch the exit itself. In the REPL it ends the session with that code,
keeping its history;
under `doge test` it fails the test that called it (`very exit. much early.`)
and the run goes on.

`env.whine(x)` is the stderr twin of `bark`: the dog barks to stdout and whines
to stderr. What `bark` printed before it is written out first, so the two keep
their order on one terminal. To a terminal `bark` writes each line as it ends; to a file
or pipe it writes lines in blocks: at the next line once a tenth of a second has
passed, before every wait (`nap.rest`, `chase.run`, a socket or HTTP call, `fetch`
on a pup, `gib`), and at the end. A program stopped by a signal loses at most the
lines of its last tenth of a second. `env.slurp()` reads to the end of standard input,
after any lines `gib` took; input that is not UTF-8 text is a catchable `IOError`.

```doge
so env

such lines = env.slurp().lines()
if not lines:
    env.whine("much empty. very sad. no input given")
    env.exit(2)
bark "read {len(lines)} lines"
wow
```

### `howl`: TCP sockets and HTTP

Raw TCP for servers and clients, plus an HTTP(S) client. Every network failure (a
refused connection, an unknown host, a broken pipe, a TLS error, a timeout, any use
of a closed socket) is a catchable `IOError`; a wrong argument type is a
`TypeError`; a port outside `0…65535` or a non-positive size is a `ValueError`.
A **Socket** is an opaque value: no fields or methods, equal only to itself, and
closed when its last reference goes.

| Member | Returns | Meaning |
|---|---|---|
| `listen(host, port)` | `Socket` | bind a TCP listener on `host:port`; port `0` lets the OS choose a free one |
| `connect(host, port[, secs])` | `Socket` | open a TCP connection to `host:port`, giving up after `secs` seconds when given |
| `accept(listener[, secs])` | `Socket` | block until a client connects (at most `secs` seconds when given), then give back the new connection |
| `port(sock)` | `Int` | the local port a listener or connection is bound to (read a port-`0` listener's real port back) |
| `peer(sock)` | `Dict` | the connection's remote endpoint as `{"host": Str, "port": Int}`; a listener is a `TypeError` |
| `send(conn, text)` | `none` | write `text` to a connection as UTF-8 |
| `send_bytes(conn, bytes)` | `none` | write raw `bytes` to a connection unchanged |
| `recv(conn, max_bytes)` | `Str` or `none` | read up to `max_bytes` bytes as text, or `none` at end of input |
| `recv_bytes(conn, max_bytes)` | `Bytes` or `none` | read up to `max_bytes` raw bytes, or `none` at end of input |
| `recv_line(conn[, max_bytes])` | `Str` or `none` | read one line, without the trailing newline (`\r\n` trimmed too), or `none` at end of input; a line longer than `max_bytes` is an `IOError` |
| `close(sock)` | `none` | close a listener or connection now (idempotent) |
| `set_timeout(conn, secs)` | `none` | make later reads on a connection an `IOError` after `secs` seconds with no data; `none` clears it |
| `get(url)` | `Dict` | HTTP(S) GET → `{"status": Int, "body": Str, "headers": Dict}` |
| `post(url, body)` | `Dict` | HTTP(S) POST of `body` as `text/plain` → `{"status": Int, "body": Str, "headers": Dict}` |
| `request(method, url[, opts])` | `Dict` | HTTP(S) request with a chosen method, headers, and body → `{"status": Int, "body": Str, "headers": Dict}` |

`recv` never splits a character: an incomplete trailing sequence waits for the
next call, invalid text is an `IOError`, and the result is at most `max_bytes`
bytes, cut at a character boundary (text an earlier `recv_line` buffered counts),
except that a single character longer than `max_bytes` comes whole.
`send_bytes`/`recv_bytes` carry raw `Bytes` unchecked, exactly as they arrive: use
them for binary data and byte-accurate framing (a `Content-Length` body). One read
takes at most 64 KiB whatever `max_bytes` says, so loop until you have what you
expect (or `none`).

`recv_line(conn, max_bytes)` caps a line's content (terminator excluded) while
reading, so a flood without a newline is cut off at the cap: a longer line is an
`IOError` (`howl.recv_line: line exceeded 16384 bytes`) that discards what was
read and leaves the connection mid-line, so answer an error and close it. Bytes
after a newline stay buffered for the next read. No `max_bytes` (or `none`) means
no cap.

Reads block forever until `howl.set_timeout(conn, secs)` bounds each wait for data
(any byte arriving restarts it): a read that waits `secs` is an `IOError`
(`howl.recv_line timed out: no data arrived for 5.0 seconds`); then close the
connection, since resuming mid-line is guaranteed only on Linux and macOS. `none`
clears it; writes are unaffected. `connect` and `accept` with `secs` give up the
same way (`howl.accept timed out: no client connected within 0.5 seconds`);
`connect` bounds each address the host resolves to, not the name lookup. A zero,
negative, or non-finite `secs` is a `ValueError`, and `set_timeout` on a listener
a `TypeError`.

For HTTP, only a transport, TLS, or timeout failure is an error, an `IOError`: a non-2xx status
comes back as an ordinary `{"status", "body", "headers"}` Dict. A malformed URL (no
scheme and host, a bad host or port, a scheme other than `http://`/`https://`) is a
`ValueError`. A request times out after 30 seconds and reads at most 10 MiB of body
(text, invalid UTF-8 becoming `U+FFFD`), both changeable in `opts`. Header keys are
lowercased; a repeated header is one entry joined with `, ` (RFC 9110 §5.3), except
`set-cookie`, always a List with one Str per cookie. A header value with bytes outside ASCII
reads as UTF-8 when it is valid UTF-8, else as Latin-1 (ISO-8859-1, as RFC 9110 §5.5
allows), so no byte is lost: `caf\xc3\xa9` and `caf\xe9` both read `café`. A reply that
is not valid HTTP, such as a header holding a control character, is an `IOError`.
Requests on one pup reuse connections and send `User-Agent: doge/<version>` unless their
headers name one; header names go out in lower case, which HTTP treats the same.

A redirect (status 301, 302, 303, 307, or 308 with a `Location`) is followed, up to 20 in a
row (one more is an `IOError`), within the one timeout; the Dict is the final response. As the
Fetch standard sets it, a 303, or a 301 or 302 answering a POST, turns into a GET without the
body and its `Content-Type`; a 307 or 308 repeats the method and body. A redirect to another origin
(scheme, host, or port) drops `Authorization`, `Cookie`, and `Proxy-Authorization`, so
credentials never reach a server they were not meant for. An error after a redirect names
the URL that failed and the one asked for: `cannot fetch https://b.example/x (redirected
from https://a.example/): ...`.

The proxy variables are honoured as curl and Python read them:
`https_proxy`/`HTTPS_PROXY` for `https://`, `http_proxy`/`HTTP_PROXY` for
`http://` (lower case first; `HTTP_PROXY` is ignored in a CGI script, where a
client could set it), skipping loopback and hosts in `no_proxy`/`NO_PROXY` (`*`,
`example.com` and its subdomains, `.example.com` subdomains only, IPs,
`10.0.0.0/8` blocks, an optional `:port`). A proxy that is not `http://` is a
`ValueError`. Every request goes through the proxy in a `CONNECT` tunnel, an `http://` one
too, so the proxy must allow `CONNECT` to the target's port (80 for `http://`).

`howl.get`/`howl.post` are a plain GET and a `text/plain` POST; `howl.request` is
the general form:

- `method` is one of `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD`, `OPTIONS`
  (case-insensitive); any other verb is a catchable `ValueError`.
- `opts`, optional, is a Dict with any of `"headers"` (Str to Str), `"body"` (a
  `Str` sent as UTF-8 or `Bytes` sent raw), `"timeout"` (seconds for the whole
  request), `"max_bytes"` (the body cap), and `"bytes"` (`true` for the body as
  `Bytes`, exactly as sent). Another key is a `ValueError`; a non-Str header value
  or other body type a `TypeError`. Headers are checked before sending: a name must
  be an RFC 9110 token (letters, digits, ``!#$%&'*+-.^_`|~``) and a value visible
  ASCII, spaces, and tabs, so a line break that would inject a header is a
  `ValueError` naming it.

```doge
so howl
so json

# A tiny echo server and its client in one script: on loopback, connect() lands
# in the backlog immediately, so one script can drive both ends.
such server = howl.listen("127.0.0.1", 0)
such client = howl.connect("127.0.0.1", howl.port(server))
howl.send(client, "much ping\n")

such conn = howl.accept(server)
bark howl.peer(conn)["host"]       # 127.0.0.1
bark howl.recv_line(conn)          # much ping
howl.send(conn, "wow pong\n")
bark howl.recv_line(client)        # wow pong

# An HTTP GET returns a status, body, and headers Dict.
such page = howl.get("https://example.com")
bark page["status"]                # 200

# A general request with a method, headers, and a JSON body.
such resp = howl.request("POST", "https://api.example.com/invoices", {
    "headers": {"Authorization": "Bearer secret", "Content-Type": "application/json"},
    "body": json.emit({"month": "2026-07"}),
})
bark resp["status"]                       # Int
bark resp["headers"]["content-type"]      # response headers, keys lowercased
wow
```

### `pack`: threads and channels

`pack.zoom` runs a function on its own OS thread, a **pup**, so work uses several
cores; `pack.fetch` waits for its result; a **bowl** is a channel pups pass values
over. Every misuse is a catchable error, never a crash.

| Member | Returns | Meaning |
|---|---|---|
| `zoom(f, args)` | `Pup` | run `f` on a new pup, called with the List `args`; returns a handle to it |
| `fetch(pup)` | the result | block until the pup finishes and return what `f` returned, or re-raise the error it hit |
| `bowl()` | `Bowl` | open a fresh, empty channel |
| `drop(bowl, value)` | `none` | send `value` into a bowl |
| `sniff(bowl[, secs])` | the value | block until a value arrives in the bowl (at most `secs` seconds when given; `0` only looks), then return it |
| `close(bowl)` | `none` | mark the bowl done: no more drops, and `sniff` raises once it is empty |

**Each pup is its own world.** Values are reference-counted and single-threaded,
so a pup shares no mutable state: the callee with its captures, each argument, and
a snapshot of the top-level variables its code can reach at `zoom` time are
**deep-copied** in, and the result is copied back. Mutating a copy changes only
that copy, so there are no races and no locks. Two things are shared instead:

- A **bowl**: every side holds the *same* channel, first-in first-out; any pup may
  drop or sniff.
- A **socket** ([`howl`](#howl-tcp-sockets-and-http)) sent as a `zoom` argument or
  `drop` payload is *transferred*: the pup takes the live connection and the
  sender's handle closes. One merely caught in the snapshot or a closure arrives
  closed, so a pup never steals a listener you still use.

The snapshot holds only what the pup could read: starting from the callee and the
arguments, every top-level variable or module constant some reachable function,
method, or class names, followed through the functions, classes, and objects those
values hold in turn. A large global the pup's code never names is not copied, and
does not slow `zoom` down. When a reachable variable cannot be copied (it holds a
Pup), `zoom` raises a catchable `TypeError` naming it, before the pup starts. Code that
takes values from another pup (it names `pack`, for `sniff` or `fetch`) may meet any
function or class, so its snapshot also holds every variable any function or class
names; one of those that cannot be copied arrives as `none`.

A **Pup** and a **Bowl** are opaque, equal only to the same handle. Sending a pup
to a pup is a `TypeError`, copying a self-referential value a `ValueError`, and a
second `fetch` of a pup a `ValueError`. A pup's error travels back: `fetch` re-raises it
with its own type, message, and location. The script exits when its top level
finishes, without waiting for pups, so `fetch` what you need first.

`sniff` never waits for a value that cannot come. Every pup holding the bowl (as an
argument, a capture, or in the snapshot) is a possible writer until it finishes;
once the bowl is empty and only sniffers hold it, `sniff` raises a catchable
`IOError` (`this bowl is empty and every writer is gone`). A pup that runs on
without dropping still holds it, so say "no more" with `close`: later drops are an
`IOError`, values already in the bowl can still be sniffed, then `sniff` raises.
`close` is idempotent. `sniff(bowl, secs)` gives up after `secs` seconds (`0` takes
a value only if one is there) with an `IOError`.

```doge
so pack

such square much n:
    return n * n
wow

# Spawn three pups, then fetch in order: fetch blocks, so output is deterministic.
such pups = []
for n in [2, 3, 4]:
    pups.append(pack.zoom(square, [n]))
for p in pups:
    bark pack.fetch(p)             # 4, 9, 16

# A bowl carries values between pups.
such bowl = pack.bowl()
pack.drop(bowl, "treat")
bark pack.sniff(bowl)              # treat
wow
```

### `json`: JSON parse and emit

Structured-data serialization. `json.parse(text[, opts])` turns a JSON document
into a Doge value; `json.emit(value)` turns a Doge value back into compact JSON
text.

| Member | Returns | Meaning |
|---|---|---|
| `parse(text[, opts])` | the value | the Doge value of the JSON document `text`; `opts` picks how numbers with a fraction read (below) |
| `emit(value)` | `Str` | `value` as compact JSON text |

The mapping between the two is direct:

| JSON | Doge |
|---|---|
| object | `Dict` (insertion-ordered; a repeated key keeps its last value) |
| array | `List` |
| string | `Str` |
| number | `Int` when it is written with no fraction or exponent, otherwise `Float` (or `Decimal`, see below) |
| `true` / `false` | `Bool` |
| `null` | `none` |

`json.emit` produces the compact form: no spaces, keys in the dict's insertion
order (`{"name":"kabosu","tags":["doge","shibe"]}`). A `Float` is written as `bark`
prints it, so it re-parses as the same `Float`: a whole number keeps its point (`3.0`,
not `3`), and a very large or small one is in exponent form (`1e300`, `2.5e-7`). A `Decimal`
is written as the digits it prints (`1.50`; see [Decimal](#decimal)). Only
`Dict`/`List`/`Str`/`Int`/`Float`/`Decimal`/`Bool`/`none` have a JSON form: emitting a Set,
an object, function, socket, or any other type is a catchable `TypeError`, and so is
a Dict with a key that is not a Str (JSON keys are text; convert the keys with
`str` first). A non-finite `Float` (JSON has no `NaN`/infinity) is a catchable
`ValueError`.

`opts` is optional. When given, it is a Dict whose only key is `"numbers"`:
`"float"` (the default) or `"decimal"`. With `{"numbers": "decimal"}`, every number
written with a fraction or exponent parses straight to an exact `Decimal` (its
digits never pass through a `Float`), while a whole number stays an `Int`. That
keeps money and rates from an external API exact end to end. Any other key or
mode is a catchable `ValueError`; a non-Dict `opts` or a non-Str mode is a
catchable `TypeError`. A number past the [size limit](SYNTAX.md#3-literals-and-types) for one Int or Decimal is a
catchable `Overflow`, and so is one read as a Float past the largest Float
(`json.parse("1e999")`, about 1.8e308), never infinity; one too small for a Float
(`1e-999`) reads as `0.0`.

Every malformed input is a catchable `ValueError` that names the offset it failed
at, counted in characters from 0 (so `text[offset]` is the character it stopped on):
a truncated document, a bad escape, trailing text after the value, a number with a
leading zero (`01`, `-007`; RFC 8259 allows a lone `0` only), or nesting deeper
than 128 levels (the depth cap that keeps a pathological or self-describing
input from exhausting the stack). Nothing here ever crashes.

```doge
so json

such config = json.parse("[1, 2.5, null, true]")
bark config[1]                       # 2.5

such doc = {"name": "kabosu", "good": true}
bark json.emit(doc)                  # {"name":"kabosu","good":true}

such rates = json.parse("[\{\"rate\": 0.86215}]", {"numbers": "decimal"})
bark rates[0]["rate"] * 100          # 86.21500 (a Decimal, never a Float)

pls
    json.parse("[1, 2,")
oh no err!
    bark err.type                    # ValueError
wow
```

### `dson`: DSON parse and emit

DSON, [Doge Serialized Object Notation](https://dogeon.xyz/), is JSON's shape in
doge-speak, and the `dson` module mirrors `json` member-for-member (`parse`,
`emit`) and maps to the exact same Doge values. Only the surface syntax differs:

- An object is `such … wow`, each pair written `"key" is value`, pairs separated by
  any of `,` `.` `!` `?` (emit uses `,`). An empty object is `such wow`.
- An array is `so … many`, elements separated by `and` or `also` (emit uses `and`).
  An empty array is `so many`.
- `yes` / `no` / `empty` are `true` / `false` / `none`.
- **Numbers are octal.** `17620` is `8080`, `-12` is `-10`, and a fraction or a
  `very`/`VERY` exponent (meaning × 8ⁿ, so `4very2` is `4 × 8² = 256`) makes it a
  `Float`. One past the largest Float is a catchable `Overflow` and one too small
  for a Float reads as `0.0`, exactly as in `json.parse`. `dson.emit` writes Ints as plain
  octal and Floats as their exact octal expansion, always with a point (`0.4` for
  `0.5`) so a whole Float stays a Float.
- A `\u` string escape takes **six octal digits** (not four hex).

The value mapping, the catchable-error contract, and the 128-level depth cap are
identical to [`json`](#json-json-parse-and-emit) (`dson.parse` takes no options;
the `"numbers"` option is `json`-only); the two codecs are interchangeable but for
how the text reads, and for a `Decimal`: octal cannot write one exactly, so `dson.emit` of a
`Decimal` is a catchable `TypeError` where `json.emit` writes it.

| Member | Returns | Meaning |
|---|---|---|
| `parse(text)` | the value | the Doge value of the DSON document `text` |
| `emit(value)` | `Str` | `value` as DSON text |

```doge
so dson

such doc = {"name": "kabosu", "age": 7, "tags": ["doge", "shibe"]}
bark dson.emit(doc)
# such "name" is "kabosu", "age" is 7, "tags" is so "doge" and "shibe" many wow

such back = dson.parse(dson.emit(doc))
bark back["age"]                     # 7
bark dson.parse("so yes and no and empty many")   # [true, false, none]
wow
```

### `nap`: time and clocks

Reading the clock, sleeping, and turning timestamps into dates. Time is measured
in seconds throughout, as a `Float` (so it mixes freely with the rest of Doge's
numbers and keeps sub-second precision).

| Member | Returns | Meaning |
|---|---|---|
| `now()` | `Float` | seconds since the Unix epoch, UTC (sub-second) |
| `mono()` | `Float` | seconds from a fixed process origin; monotonic, so only *differences* between readings are meaningful |
| `rest(seconds)` | `none` | sleep for `seconds` (an Int or Float) |
| `stamp(secs)` | `Str` | the ISO-8601 UTC string for a unix timestamp |
| `stamp(secs, zone)` | `Str` | the ISO-8601 local time in the IANA zone `zone`, with its numeric offset |
| `offset(secs, zone)` | `Int` | seconds east of UTC in effect in the IANA zone `zone` at `secs` |
| `parse(text)` | `Float` | unix seconds for an RFC 3339 timestamp (`Z` or a numeric offset, optional fraction) |

Use `now()` for wall-clock time and `mono()` for measuring: it never jumps when the
system clock is adjusted. `now()` never fails (a clock set before 1970 reads
negative). `rest` of a negative, non-finite, or out-of-range duration is a
catchable `ValueError` (an Int past the largest Float an `Overflow`).

`stamp` writes whole-second UTC (`nap.stamp(0)` is `"1970-01-01T00:00:00Z"`), only
for the years 0000 to 9999 (timestamps -62167219200 to 253402300799); any other
timestamp is a `ValueError`. `parse` reads RFC 3339: `"YYYY-MM-DDTHH:MM:SS"`, an
optional fraction (`.5`, any number of digits, kept in the Float), then the
required zone, `Z` or `+HH:MM`/`-HH:MM` (`"2024-05-01T14:00:00+02:00"` is noon
UTC). `T` and `Z` may be lower case; every field has its exact width and the date
must exist (`2024-02-29` parses, `2023-02-29` and a leap second `:60` do not). It
also reads the `+HH:MM:SS` offsets `stamp` writes for historical zones, so
everything `stamp` writes reads back to the same instant. Anything else (a space
for the `T`, no zone, `+0200`) is a `ValueError` saying what is wrong.

With an IANA zone (`"Europe/Amsterdam"`, `"UTC"`), `stamp` writes the local time
and the offset in effect then, DST included:
`nap.stamp(1784116800, "Europe/Amsterdam")` is `"2026-07-15T14:00:00+02:00"`. The
offset is always numeric (`"UTC"` gives `+00:00`), widening to `+HH:MM:SS` for
historical offsets that are not a whole minute; `offset` returns it as Int seconds
(`3600` in an Amsterdam winter). Fractions round down. Zone rules come from the
OS database, with a bundled copy as the fallback, so instants before 1970 can
differ between machines that trim old history. An unknown zone is a `ValueError`
naming it, a non-Str zone a `TypeError`, and a local time outside the years 0000
to 9999 a `ValueError`; `offset` takes timestamps from -377705023201 to
253402207200 (where the zone rules end, 9999-12-30T22:00:00Z), any other being a
`ValueError` naming that span.

```doge
so nap

such start = nap.mono()
nap.rest(0.05)
bark nap.mono() - start >= 0.05      # true

bark nap.stamp(946684800)            # 2000-01-01T00:00:00Z
bark nap.parse("2000-01-01T00:00:00Z") == 946684800   # true

bark nap.stamp(1784116800, "Europe/Amsterdam")   # 2026-07-15T14:00:00+02:00
bark nap.parse("2026-07-15T14:00:00+02:00")      # 1784116800.0
bark nap.parse("2000-01-01T00:00:00.25Z")        # 946684800.25
bark nap.offset(1768478400, "Europe/Amsterdam")  # 3600 (winter)

pls
    nap.parse("not a date")
oh no err!
    bark err.type                    # ValueError
wow
```

### `roll`: random numbers and sampling

Rolling dice, picking, shuffling, and drawing samples. The generator is seeded
from the operating system's random source on first use (the clock if there is
none), so every run differs; call `seed` to fix the sequence and make a run
reproducible. It is a fast statistical generator (`xoshiro256**`), and its output
can be predicted from earlier draws: it is **not for secrets**. Use
[`crypto.token`](#crypto-hashing-hmac-and-secure-randomness) for keys, tokens,
and passwords.

| Member | Returns | Meaning |
|---|---|---|
| `seed(n)` | `none` | seed the generator with an Int, so the following draws repeat next run |
| `int(low, high)` | `Int` | a uniform Int in the **inclusive** range `[low, high]`; the bounds may be Ints of any size |
| `float()` | `Float` | a uniform Float in `0.0 <= x < 1.0` |
| `choice(list)` | element | one random element of a non-empty List |
| `shuffle(list)` | `List` | a new List with the same elements in random order |
| `sample(list, k)` | `List` | a new List of `k` elements drawn from distinct positions |

`shuffle` and `sample` return a **new** List and leave their argument untouched;
like every module function, they do not mutate in place (that is what list methods
such as `xs.append` are for). `sample` draws by position, so if the List holds
duplicate values the sample may too, but no position is drawn twice.

`int` with `low` above `high` is a catchable `ValueError` (there is no empty
range), `choice` of an empty List is a `ValueError`, and `sample` needs
`0 <= k <= len(list)` or it is a `ValueError` too, never a crash.

Seeding is per **pup**: `seed` fixes only the calling thread's generator, and a pup
spawned by `pack.zoom` starts from its own freshly seeded stream. A single-threaded
script is fully reproducible after `seed`.

```doge
so roll

roll.seed(42)                        # reproducible from here

bark roll.int(1, 6)                  # a d6 roll, 1..6
bark roll.float() < 1.0              # true, always in [0, 1)
bark roll.choice(["heads", "tails"]) # heads or tails
bark roll.shuffle([1, 2, 3])         # e.g. [3, 1, 2]
bark roll.sample([1, 2, 3, 4, 5], 2) # two distinct picks

pls
    roll.choice([])
oh no err!
    bark err.type                    # ValueError
wow
```

### `chase`: subprocess

`chase.run` runs another program directly (never through a shell, so arguments
need no quoting), waits for it, and gives back a Dict of what happened. Both output
streams are captured, and failing to launch it is a catchable `IOError`.

| Member | Returns | Meaning |
|---|---|---|
| `run(cmd, args, stdin)` / `run(cmd, args, stdin, opts)` | `Dict` | run `cmd` with the Str `args`, optionally feeding `stdin`, then give back `{"code": Int, "stdout": Str, "stderr": Str}` |

`cmd` is a Str program name or path, `args` a `List` of `Str`, and `stdin` a Str or
`Bytes` to feed it, or `none`. A wrong type is a `TypeError` and a NUL in `cmd` or
an argument a `ValueError`, checked before anything is launched.

`opts`, when given, is a Dict with any of these keys (any other is a `ValueError`):

| Key | Meaning |
|---|---|
| `"timeout"` | seconds (Int or Float, above 0) the program may run; past it, the program is killed and `run` raises a catchable `IOError` |
| `"cwd"` | the directory (a Str) to run it in; one that does not exist is an `IOError` |
| `"env"` | a Dict of variables to set (Str values) or remove (`none`) for the program; the rest of your environment is passed on unchanged |
| `"bytes"` | `true` to get `stdout` and `stderr` as `Bytes`, exactly as written |

`code` is the exit status (`0` on success; on Unix, minus the signal number when a
signal killed it, `-9` for `kill -9`). Output that is not UTF-8 text is an
`IOError` naming the first bad byte unless `"bytes"` is set. A program that ignores
`stdin` is fine, and one writing a lot never deadlocks against `run`. Without a
timeout, `run` waits as long as the program runs and its output stays open (a
background process it started can hold it), so give a `"timeout"` to anything that
might not finish; it stops the program, not processes it started.

```doge
so chase

such hello = chase.run("echo", ["much", "wow"], none)
bark hello["code"]                   # 0
bark hello["stdout"]                 # much wow

# Feed a program on its standard input.
such shout = chase.run("cat", [], "such input\n")
bark shout["stdout"]                 # such input

# Options: extra variables, and a time limit.
such greeted = chase.run("sh", ["-c", "echo $GREETING"], none, {"env": {"GREETING": "wow"}})
bark greeted["stdout"]               # wow
pls
    chase.run("sleep", ["10"], none, {"timeout": 0.5})
oh no err!
    bark err.message                 # chase.run: sleep ran past its timeout of 0.5 seconds, ...

pls
    chase.run("doge-no-such-program", [], none)
oh no err!
    bark err.type                    # IOError
wow
```

### `crypto`: hashing, HMAC, and secure randomness

What an app needs to authenticate users: store a password, sign a cookie, mint an
unguessable token, and compare secrets without leaking timing. Digests and keys
are `Bytes` (render one with `.hex()`); every `data`, `key`, and password may be a
`Str` (its UTF-8 bytes) or `Bytes`. A wrong type is a catchable `TypeError`.

| Member | Returns | Meaning |
|---|---|---|
| `sha256(data)` | `Bytes` | the 32-byte SHA-256 digest of a `Str` or `Bytes` |
| `sha512(data)` | `Bytes` | the 64-byte SHA-512 digest of a `Str` or `Bytes` |
| `hmac_sha256(key, data)` | `Bytes` | the 32-byte HMAC-SHA-256 of `data` under `key`; each is a `Str` or `Bytes` |
| `token(n)` | `Bytes` | `n` cryptographically secure random bytes from the operating system, at most 1 MiB (1048576) per call |
| `same(a, b)` | `Bool` | whether two `Str`/`Bytes` are equal, compared in constant time |
| `hash_password(password)` | `Str` | a salted, deliberately slow Argon2id hash of a `Str`/`Bytes` password, to store |
| `verify_password(password, hash)` | `Bool` | whether `password` is the one a stored `hash` was made from |

`token` draws from the operating system's secure random source, unpredictable and
independent of `roll` (which is **not** for secrets). A length of zero or less, or
above 1 MiB (1048576 bytes), is a `ValueError`; for more, join several tokens.

Store passwords with `hash_password`, never `sha256`: a fast digest lets whoever
steals the hashes test billions of guesses a second. `hash_password` is Argon2id
(RFC 9106, OWASP's first choice) at OWASP's baseline cost, 19 MiB and 2 passes, so
each guess costs memory and time (a fraction of a second, by design), with a fresh
16-byte salt per call, so the same password never hashes the same twice. The result
is a standard PHC string, `$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>`, that
other Argon2 libraries read and write too. `verify_password` takes the algorithm,
cost, and salt back from it, so hashes made at another cost or as Argon2i/Argon2d
still verify, and compares in constant time. A `hash` that is not such a string is
a `ValueError`; one asking for more memory than there is, an `Overflow`.

`same` is `==` whose running time does not depend on where two equal-length
secrets first differ, so timing leaks nothing; use it for signed cookies and API
keys. Values of different length are simply unequal.

```doge
so crypto

# Store a password as a slow, salted hash; check a login against it.
such stored = crypto.hash_password("hunter2")
bark crypto.verify_password("hunter2", stored)   # true
bark crypto.verify_password("hunter3", stored)   # false

# A digest, and an HMAC that signs a session id.
bark crypto.sha256("much data").hex()
such cookie = crypto.hmac_sha256("server-key", "user=42")
bark cookie.hex()

# A fresh, unguessable session token.
such session = crypto.token(32)
bark len(session)                    # 32

# Verify a cookie without leaking timing.
bark crypto.same(cookie, crypto.hmac_sha256("server-key", "user=42"))   # true

pls
    crypto.token(0)
oh no err!
    bark err.type                    # ValueError
wow
```

A `so <name>` import that is not a stdlib module resolves to the user file
`<name>.doge` next to the importer; see [SYNTAX.md](SYNTAX.md) §9.
