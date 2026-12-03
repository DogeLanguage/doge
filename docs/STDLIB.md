# Doge Standard Library

Builtins are always in scope; modules are pulled in with `so <name>` at the top of
the script (import syntax and rules: [SYNTAX.md](SYNTAX.md) §9). All of it is
implemented in Rust inside `doge-runtime`.

## Builtins (no import needed)

| Builtin | Meaning |
|---|---|
| `len(x)` | character count of a Str, byte count of a Bytes, element count of a List/Dict |
| `str(x)` | convert to Str (the same display form `bark` prints; a Float is the shortest text that reads back as it, see [SYNTAX.md](SYNTAX.md) §3) |
| `int(x)` | convert to Int: a whole number of any size up to the 32 MiB limit per number from a Str, a Float/Decimal truncated toward zero, a Bool to 0/1. A NaN is a catchable `ValueError` and an infinity a catchable `Overflow` |
| `float(x)` | convert to Float; an Int or Decimal past the largest Float (about 1.8e308) is a catchable `Overflow`, never infinity. A Str (surrounding whitespace ignored) reads as an IEEE 754 double: any Int or Float literal (`"42"`, `"2.5e-3"`, `"1E5"`) with an optional sign, or a point with digits on one side only (`"5."`, `".5"`). `"inf"`, `"infinity"`, and `"nan"` (any case, optional sign) are infinity and NaN, a number past the largest Float (`"1e999"`) is infinity, and one too small is `0.0` |
| `dec(x)` | convert to an exact Decimal: a Str/Int exactly, a Float via its shortest decimal form (so `dec(0.1)` is `0.1`, not binary noise), a Decimal unchanged |
| `bytes(x)` | convert to Bytes: a Str is UTF-8-encoded, a List of Ints (each 0–255) becomes those bytes, a Bytes is returned unchanged |
| `range(n)` / `range(a, b)` | a List of Ints `0 … n-1`, or `a … b-1` |
| `gib()` / `gib("prompt")` | read one line from standard input as a Str, or `none` at end of input |

`range` bounds must be Ints, and the List is empty when the end is not past the
start. A bound outside the 64-bit range is a catchable `ValueError`; a List too
large to fit in memory (`range(0, 2**62)`) is a catchable `Overflow`, raised before
any Int is built — count with a `while` loop instead.

`gib` reads a single line of user input. An optional prompt (which must be a Str)
is printed first, without a trailing newline, so the user types on the same line;
`gib()` with no prompt just reads. The returned Str has its trailing newline
stripped, and at end of input (Ctrl-D, or a closed pipe) `gib` returns `none`:

```doge
such name = gib("who is a good dog? ")
bark "much hello {name}"
```

## Collection methods (no import needed)

Lists, Dicts, Bytes, and Strs carry their own methods, called on the value with
`.` and no import, like a field access that runs. A method on a value that has
none, or an unknown method name, is a catchable error (`pls`/`oh no`), as is a
wrong argument count. A List or Dict method read without a call
(`such push = xs.append`) is a bound method: a first-class value that runs the
method on that same List or Dict ([SYNTAX.md](SYNTAX.md#8-objects)). Bytes and Str
methods are only ever called directly.

```doge
such xs = [3, 1, 2]
xs.append(4)          # [3, 1, 2, 4]
xs.sort()             # [1, 2, 3, 4]
bark xs.pop()         # 4
```

### List methods

| Method | Returns | Meaning |
|---|---|---|
| `append(item)` | `none` | add `item` to the end |
| `pop()` | the element | remove and return the last element (empty List is a catchable error) |
| `insert(i, item)` | `none` | insert before index `i`; `i` may be negative (from the end) and `i == len()` appends |
| `remove(item)` | `none` | remove the first element equal to `item` (not found is a catchable error) |
| `index_of(item)` | `Int` | index of the first element equal to `item` (not found is a catchable error) |
| `contains(item)` | `Bool` | whether any element equals `item` |
| `sort()` / `sort(key)` | `none` | sort in place, stably; see [Sorting](#sorting) |
| `reverse()` | `none` | reverse in place |
| `clear()` | `none` | remove every element |

`append`, `insert`, `remove`, `sort`, `reverse`, and `clear` change the list in
place and give back `none`.

#### Sorting

`xs.sort()` orders the elements themselves; `xs.sort(key)` calls the function
value `key` (a `such` function, a nested function, a module function, a builtin,
or a bound method) once per element and orders the elements by what it returns.
The sort is stable: elements with equal keys keep their original order. For
descending order, sort then call `xs.reverse()` (which also flips the order of
ties).

Keys (or the elements, without a key) must be all numbers, all Strs, all Bytes,
or all Lists. Numbers sort by value across Int, Float, and Decimal, except that a
Decimal and a Float never sort together — convert one with `dec()` or `float()`,
as in arithmetic. A NaN has no order, so every NaN sorts after all the other
numbers. Strs and Bytes sort lexicographically. Lists compare item by
item — first items, then second items, and so on; a List that is a prefix of a
longer one sorts first, and nested Lists compare the same way. Items at the same
position follow the same rules. Anything else — a Str beside an Int, a Dict, a
Bool, `none` — is a catchable `TypeError` naming what was found and
where; an error raised inside `key` propagates unchanged. The list is sorted from
a snapshot taken before the first `key` call, so if `key` changes the list, those
changes are replaced by the sorted elements.

```doge
such by_date_then_amount much p:
    return [p["date"], p["amount"]]
wow
payments.sort(by_date_then_amount)   # by date, then amount within a date
payments.reverse()                   # newest first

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
| `remove(key)` | the value | remove `key` and return its value (missing key is a catchable error) |
| `clear()` | `none` | remove every entry |

Dicts are **insertion-ordered**: `keys()`, `values()`, `items()`, and printing a
dict all follow the order keys were first inserted. Assigning to an existing key
updates its value but keeps its original position.

### Bytes methods

`Bytes` is raw binary data — the byte-based counterpart of the char-based `Str`,
for data that is not text (file contents, hashes, binary formats). Build one with
`bytes(x)`; there is no literal. It is immutable, like `Str`.

Where `Str` operations count characters, `Bytes` operations count bytes: `len(b)`
is the byte count and `b[i]` is an `Int` 0–255. Iterating a `Bytes` yields those
Ints, `int in b` tests byte membership (and `bytes in b` a contiguous sub-slice),
`b + b` concatenates, slicing yields a `Bytes`, and `==`/ordering compare
byte-wise. Printing (and `str(b)`) shows the `b"..."` form — printable ASCII
literally, other bytes as `\xNN`.

| Method | Returns | Meaning |
|---|---|---|
| `hex()` | `Str` | the bytes as lowercase hexadecimal (`bytes("hi").hex()` is `"6869"`) |
| `b64()` | `Str` | the bytes as standard base64 (RFC 4648, with padding — `bytes("hi").b64()` is `"aGk="`) |
| `b64url()` | `Str` | the bytes as URL-safe base64 (RFC 4648 §5: `-` and `_` for `+` and `/`, no padding), the form tokens in URLs and JWTs use (`bytes([251, 255]).b64url()` is `"-_8"`) |
| `decode()` | `Str` | the bytes decoded as UTF-8 text; invalid UTF-8 is a catchable `ValueError` |
| `find(needle[, start])` | `Int` | byte offset of the first `needle` (a `Bytes`) at or after `start` (default 0), or `-1` when absent — for locating a boundary in a raw byte stream without decoding it |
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
bark body.find(bytes("--X--"))     # 0
bark body.contains(bytes("body"))  # true
bark len(body.split(bytes("--X--"))) # 3
```

### Str methods

A `Str` has three methods, all decoding text into `Bytes`; every other string
transform lives in the [`strings`](#strings-text-helpers) module. The base64
decoders accept only the canonical encoding (RFC 4648 §3.5): a stray character,
wrong padding, or nonzero bits past the last byte (`"aGl="` for `"aGk="`) is a
catchable `ValueError`, so every Bytes has exactly one encoding that decodes to it.

| Method | Returns | Meaning |
|---|---|---|
| `from_b64()` | `Bytes` | decode a standard base64 `Str`, padding included; malformed input is a catchable `ValueError` |
| `from_b64url()` | `Bytes` | decode a URL-safe base64 `Str`, with or without its padding; malformed input is a catchable `ValueError` |
| `from_hex()` | `Bytes` | decode a hex `Str` (upper- or lowercase); malformed input is a catchable `ValueError` |

### Decimal

`Decimal` is exact base-10 arithmetic — the companion to `Float` for money and any
calculation that must be exact rather than the nearest binary approximation. Build
one with `dec(x)`; there is no literal. It has no methods (operators do the work).

A `Decimal` is exact and arbitrary precision, up to the size limit every number
shares: 32 MiB, about 80 million digits counted as the Decimal is written out in full
(integer part and fraction). A result past it, or a `dec(...)` of a Str past it
(`dec("1e999999999")`), is a catchable `Overflow` raised before anything is computed
([SYNTAX.md](SYNTAX.md) §3). It participates in the ordinary operators, with two rules
that keep exactness honest:

- **Int and Decimal mix** (both are exact), promoting to `Decimal`: `1 + dec("0.5")`
  is `dec("1.5")`.
- **Float and Decimal do not mix** in arithmetic — silently folding an inexact
  `Float` into an exact `Decimal` would corrupt it, so it is a catchable `TypeError`.
  Convert one side first (`dec(x)` or `float(x)`). Comparison still works across all
  three numeric types.

`Decimal / Decimal` is a `Decimal` (exact when the division terminates, otherwise
rounded to a fixed scale). `//` and `%` follow the same floor/modulo rules as Ints,
and `Decimal ** <non-negative Int>` stays an exact Decimal. Printing keeps the value's
own scale (`dec("0.10")` shows `0.10`), while equality is by value (`dec("0.10") ==
dec("0.1")`). `int(d)` truncates toward zero; `float(d)` rounds to the nearest Float.

```doge
bark dec("0.1") + dec("0.2")   # 0.3      (Float 0.1 + 0.2 is 0.30000000000000004)
such price = dec("19.99")
bark price * 3                 # 59.97
bark dec("1") / dec("4")       # 0.25
bark dec("0.10") == dec("0.1") # true
```

`dec` and `json`/`dson`: `json.emit` writes a Decimal as a bare JSON number (JSON has
no decimal type, so a plain `json.parse` reads it back as a Float, and
`json.parse(text, {"numbers": "decimal"})` reads it back exactly). `dson` numbers
are octal and so have no faithful Decimal form — `dson.emit` of a Decimal is a
catchable `TypeError`, like any other unserializable value.

## Modules

| Module | Members |
|---|---|
| `nerd` | `abs`, `sqrt`, `floor`, `ceil`, `round`, `min`, `max`, `pow`, `log`, `exp`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `isnan`, `isinf`; constants `pi`, `e`, `inf`, `nan` |
| `strings` | `beeg` (uppercase), `smoll` (lowercase), `trim`, `split`, `join`, `contains`, `index`, `replace` |
| `hunt` | `test`, `find`, `find_all`, `groups`, `replace` — regular-expression matching |
| `fetch` | `read`, `write`, `append`, `read_bytes`, `write_bytes`, `exists`, `delete`, `list`, `make_dir`, `remove_dir`, `rename`, `copy`, `stat`, `join`, `basename`, `ext` — files, directories, metadata, and path helpers |
| `env` | `args`, `get` — command-line arguments and environment variables |
| `howl` | `listen`, `connect`, `accept`, `port`, `peer`, `send`, `send_bytes`, `recv`, `recv_bytes`, `recv_line`, `set_timeout`, `close`, `get`, `post`, `request` — TCP sockets and an HTTP(S) client |
| `json` | `parse`, `emit` — JSON to and from Doge values |
| `dson` | `parse`, `emit` — DSON (Doge Serialized Object Notation) to and from Doge values |
| `nap` | `now`, `mono`, `rest`, `stamp`, `offset`, `parse` — clocks, sleep, UTC timestamps, and local time in IANA zones |
| `pack` | `zoom`, `fetch`, `bowl`, `drop`, `sniff`, `close` — threads (pups) and channels (bowls) |
| `chase` | `run` — run an external program and capture its output |
| `roll` | `seed`, `int`, `float`, `choice`, `shuffle`, `sample` — random numbers and sampling |
| `crypto` | `sha256`, `sha512`, `hmac_sha256`, `token`, `same`, `hash_password`, `verify_password` — hashing, HMAC, secure random bytes, constant-time compare, and password storage |

A member is either a function, like `nerd.sqrt(16)` or `strings.beeg("wow")`, or a
constant (`nerd.pi`). Arity and unknown-member errors are caught at compile time
from a module table in the compiler that mirrors the runtime.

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
| `min(a, b)` / `max(a, b)` | the winner, unchanged | the smaller or larger number, keeping its own type; a tie returns `a`, except that `-0.0` counts as below `0` (IEEE 754 `minimum`/`maximum`), and a NaN on either side gives NaN |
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
bark nerd.max(3, 7.5)   # 7.5
bark nerd.pow(2, 100)   # 1267650600228229401496703205376
bark nerd.log(1024, 2)  # 10.0
bark nerd.isnan(nerd.nan)   # true
```

### `strings`: text helpers

Every argument must be a Str (`join` takes a List of Strs), or it is a catchable
`TypeError`. Offsets count characters, like every `Str` operation.

| Member | Returns | Meaning |
|---|---|---|
| `beeg(s)` / `smoll(s)` | `Str` | every letter uppercased / lowercased |
| `trim(s)` | `Str` | leading and trailing whitespace removed |
| `split(s, sep)` | `List` | the pieces between each `sep`, empty pieces kept; an empty `sep` is a catchable `ValueError` |
| `join(parts, sep)` | `Str` | the Strs in `parts` joined with `sep` |
| `contains(s, sub)` | `Bool` | whether `sub` occurs in `s` |
| `index(s, sub)` | `Int` | the character offset of the first `sub`, or `-1` when absent |
| `replace(s, old, new)` | `Str` | every `old` replaced by `new`; an empty `old` is a catchable `ValueError` |

```doge
so strings

bark strings.beeg("wow")                  # WOW
bark strings.split("a,,b", ",")           # ["a", "", "b"]
bark strings.join(["much", "wow"], " ")   # much wow
bark strings.index("héllo", "l")          # 2
```

### `hunt` — regular expressions

Pattern matching over a Str: the dog hunts a pattern through the text. Every member
takes the pattern as its first argument and the text to search as its second; both
must be a Str, or it is a catchable `TypeError`. An invalid pattern is a catchable
`ValueError` (`err.type == "ValueError"`), never a crash; its message names the
problem, the character it starts at (counting from 1), and a fix:
`the pattern "ab(cd" is not valid: a group opened with ( is never closed at character 3; add the missing )`.
Matches come back as the matching *substrings*, so character indexing is never a
concern. Each thread keeps its 128 most recently used patterns compiled, so a
pattern used in a loop is compiled once.

| Member | Returns | Meaning |
|---|---|---|
| `test(pat, text)` | `Bool` | whether `pat` matches anywhere in `text` |
| `find(pat, text)` | `Str` or `none` | the first substring that matches, or `none` when there is no match |
| `find_all(pat, text)` | `List` of `Str` | every non-overlapping match, in order (an empty List when none) |
| `groups(pat, text)` | `List` or `none` | the capture groups of the first match — group 0 (the whole match) first; a group that did not participate is `none`. `none` overall when `pat` does not match |
| `replace(pat, text, repl)` | `Str` | every match replaced by `repl`, which may reference groups as `$1`, `$name`, `${1}` or `${name}` (`$$` is a literal `$`) |

The pattern syntax is the standard one (character classes `[0-9]`, anchors `^`/`$`,
quantifiers `*`/`+`/`?`, groups `(...)`, alternation `|`); the engine matches in
linear time, so no pattern can hang the program. A backslash escape like `\d` or
`\w` must be written `\\d` / `\\w` in a Doge string literal, since a bare backslash
is a string escape (only `\n`, `\t`, `\r`, `\0`, `\"`, `\\`, `\{`, `\}`, `\xNN`,
`\u{…}` are known) — the character classes `[0-9]`, `[a-z]` and the like need no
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

# A no-match lookup is `none`, and a bad pattern is catchable.
bark hunt.find("nope", "text")                 # none
pls
    hunt.find("[", "text")
oh no err!
    bark err.type                              # ValueError
wow
```

### `fetch` — file I/O

Every path must be a Str, the text operations take/return a Str, and the binary
operations take/return `Bytes`; anything else is a catchable `TypeError`. Every OS
failure — a missing file, a permission problem — is a catchable `IOError`
(`err.type == "IOError"`), never a crash. Read a file whose bytes are not valid
text with `read` and it is an `IOError`; use `read_bytes` for binary files.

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
sees the old contents or the new, never half a file. A symlink is followed (the
file it names is replaced), an existing file keeps its permissions, and a
read-only file is an `IOError`, as with a plain write; the directory must let you
create files. `append` adds in place. A path holding a NUL character is a
catchable `ValueError`. An `IOError` message carries the operating system's own
words (`cannot read notes.txt: No such file or directory`); a non-text file read
with `read` names the first bad byte. `list` raises an `IOError` naming an entry
whose name is not UTF-8 (shown with `\xNN` escapes), since no Str could name it to
open it.

`stat` returns a Dict with three keys: `size` (an `Int` byte count), `modified`
(a `Float` of Unix seconds, negative before the epoch), and `is_dir` (a `Bool`).
`join`, `basename`, and `ext` never touch the filesystem — they are pure string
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
```

### `env` — arguments and environment

| Member | Returns | Meaning |
|---|---|---|
| `args()` | `List` of `Str` | the script's command-line arguments, excluding the program name |
| `get(name)` | `Str` or `none` | the value of environment variable `name`, or `none` when it is unset |

`env.args()` reflects the arguments after the script when run with
`doge bark script.doge alpha beta` (`["alpha", "beta"]`), or the arguments to a
standalone `doge build` binary. `env.get(name)` needs a Str name; an unset
variable reads back as `none`. A name no variable can have (empty, or holding `=`
or a NUL) and a value that is not UTF-8 text are catchable `ValueError`s, never a
`none` that would read as unset.

### `howl` — TCP sockets and HTTP

Networking. Raw TCP for building servers and clients, plus a minimal HTTP(S)
client. Every network failure — a refused connection, an unknown host, a broken
pipe, a TLS or timeout error, or any operation on a closed socket — is a catchable
`IOError` (`err.type == "IOError"`), never a crash. A wrong argument type (a
non-Str host, a non-Socket where one belongs) is a catchable `TypeError`, and a
port outside `0…65535` or a non-positive `recv`/`recv_line` size is a catchable
`ValueError`.

A **Socket** is a value like any other: it can be stored, passed to a function, or
returned. Sockets are opaque — they have no fields or methods, compare equal only
to the very same socket, and close automatically when the last reference is
dropped. `howl.listen` and `howl.accept` are for servers; `howl.connect` is for
clients; both ends read and write with `send`/`recv`/`recv_line`.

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

`recv` carries one `Str` type: it never splits a multi-byte character across two
reads (an incomplete trailing sequence is held for the next call, so every read
returns at least one whole character or `none`), and bytes that are not valid text
are an `IOError`. The text `recv` returns is at most `max_bytes` bytes, cut at the
last character boundary that fits, including text an earlier `recv_line` already
buffered. The one exception: when the next character alone is longer than
`max_bytes` (`recv(conn, 1)` facing `é`), `recv` returns that whole character, so
it can exceed `max_bytes` by up to 3 bytes. `send_bytes`/`recv_bytes` are the binary counterpart: they carry
raw `Bytes` with no UTF-8 validation, so non-text data is never an error and each
`recv_bytes` returns bytes exactly as they arrive — the way to handle a binary
upload or byte-accurate framing (a `Content-Length` body), where `recv`'s
partial-character buffering would get the count wrong. `max_bytes` is an upper
bound, not a buffer size: one read takes at most 64 KiB whatever `max_bytes` says,
so read in a loop until the data you expect (or `none`) has arrived.

`recv_line(conn)` reads until a newline however long the line is. A line-based
server facing untrusted peers should pass a cap: `recv_line(conn, max_bytes)` limits
the line's content to `max_bytes` bytes (a positive `Int`), not counting the `\n` or
`\r\n` terminator, and enforces it while reading — a peer that sends a flood
without a newline is cut off once the cap is passed, never buffered in full. A
longer line is a catchable `IOError` (`howl.recv_line: line exceeded 16384 bytes`);
the bytes of it read so far are discarded and the connection is left mid-line, so
treat it as unusable — answer an error (HTTP `431`, say) and close it. A line that
fits returns exactly as without a cap, and bytes after its newline stay buffered for
the next `recv`/`recv_bytes`/`recv_line`. Omitting `max_bytes` (or passing `none`)
means no cap; any other non-`Int` is a catchable `TypeError`.

Raw TCP reads block forever by default. `howl.set_timeout(conn, secs)` bounds how
long a connection's reads wait: afterwards, a `recv`, `recv_bytes`, or `recv_line`
that sees no data for `secs` seconds (a positive Int or Float) is a catchable
`IOError` (`howl.recv_line timed out: no data arrived for 5 seconds`), so a server
can drop an idle client instead of holding it forever. The bound is on each wait
for data, not on the whole call: any bytes arriving restart it, so a `recv_line`
fed by a peer that trickles in one byte every few seconds never times out, even if
the full line takes far longer than `secs`. After a timeout, the portable response
is to close the connection; a retry that continues from the bytes already buffered
(half a line, part of a character) is guaranteed only on Linux and macOS.
`howl.set_timeout(conn, none)` clears the timeout back to blocking forever. A zero,
negative, non-finite, or absurdly large `secs` is a catchable `ValueError`, a
non-number is a `TypeError`, a listening socket is a `TypeError`, and a closed
socket is an `IOError`. Writes (`send`/`send_bytes`) are not affected.

`connect` and `accept` with `secs` (a positive number; `none` means no limit) raise
a catchable `IOError` when the time runs out (`howl.accept timed out: no client
connected within 0.5 seconds`); `connect` bounds each address the host resolves
to, while looking the name up is left to the operating system.

`howl.get`/`howl.post`/`howl.request` time out after 30 seconds unless `opts` says
otherwise (a catchable `IOError`). For HTTP, only a transport, TLS, or timeout
failure is an error — a non-2xx response (a `404`, say) comes back as an ordinary
`{"status", "body", "headers"}` Dict, so the script decides what a status means.
A malformed URL (one without a scheme and host, like `"example.com"`, an invalid
host or port, or a scheme other than `http://`/`https://`) is a catchable
`ValueError` that says so. The body is read as text (bytes that are not UTF-8
become `U+FFFD`), up to 10 MiB; a longer body is a catchable `IOError`.
Every HTTP response carries a `"headers"` Dict whose keys are lowercased, so
`resp["headers"]["content-type"]` reads the same regardless of how the server cased
the header. A header the server repeats is one entry, its values joined with `, `
(RFC 9110 §5.3), except `set-cookie`, which is always a List of Str, one per
cookie. Requests on one pup reuse their connections (keep-alive). The proxy
variables are honoured as curl and Python read them: `https_proxy`/`HTTPS_PROXY`
for `https://` URLs and `http_proxy`/`HTTP_PROXY` for `http://` (lower case first;
upper-case `HTTP_PROXY` is ignored in a CGI script, where a client could set it),
skipping hosts listed in `no_proxy`/`NO_PROXY` (`*`, `example.com` with its
subdomains, `.example.com` for subdomains only, IPs, `10.0.0.0/8` blocks, an
optional `:port`) and loopback. A proxy must be an `http://` URL; any other is a
`ValueError`.

`howl.get`/`howl.post` are the shorthand for a plain GET and a `text/plain` POST.
`howl.request(method, url, opts)` is the general form for real APIs — a chosen method,
custom headers, and a typed body:

- `method` is one of `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD`, `OPTIONS`
  (case-insensitive); any other verb is a catchable `ValueError`.
- `opts` is optional. When given, it is a Dict with the optional keys `"headers"` (a
  Dict of Str→Str), `"body"` (a `Str`, sent as UTF-8, or `Bytes`, sent raw),
  `"timeout"` (seconds for the whole request), `"max_bytes"` (the body cap, a
  positive Int), and `"bytes"` (`true` gives the body as `Bytes`, exactly as sent,
  for downloads). Any other key is a catchable `ValueError`, and a non-Str header
  value or a body that is neither `Str` nor `Bytes` is a catchable `TypeError`.
  Headers are checked before anything is sent: a name must be an RFC 9110 token
  (letters, digits, ``!#$%&'*+-.^_`|~``) and a value visible ASCII, spaces, and
  tabs, so a line break that would inject a header of its own is a catchable
  `ValueError` naming the header. Omitting `opts` sends no extra headers and no
  body.

```doge
so howl

# A tiny echo server and its client in one script — on loopback, connect() lands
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
```

### `pack` — threads and channels

Parallel execution. `pack.zoom` runs a function on its own OS thread — a **pup** —
so real work happens on several cores at once; `pack.fetch` waits for a pup's
result; and a **bowl** is a channel (`bowl`/`drop`/`sniff`) pups pass values over.
Every misuse — a non-callable `zoom`, a second `fetch` of the same pup, a wrong
handle type, an un-sendable value — is a catchable error, never a crash.

| Member | Returns | Meaning |
|---|---|---|
| `zoom(f, args)` | `Pup` | run `f` on a new pup, called with the List `args`; returns a handle to it |
| `fetch(pup)` | the result | block until the pup finishes and return what `f` returned, or re-raise the error it hit |
| `bowl()` | `Bowl` | open a fresh, empty channel |
| `drop(bowl, value)` | `none` | send `value` into a bowl |
| `sniff(bowl[, seconds])` | the value | block until a value arrives in the bowl (at most `seconds` when given; `0` only looks), then return it |
| `close(bowl)` | `none` | mark the bowl done: no more drops, and `sniff` raises once it is empty |

**Each pup is its own world.** Doge values are reference-counted and
single-threaded, so a pup never shares mutable state with the thread that spawned
it. Instead, everything a pup needs is **deep-copied** across the boundary when it
starts: the callee and its captured variables, each argument, and a snapshot of the
script's top-level variables as they were at `zoom` time. The return value is copied
back the same way. A pup mutating a copied list or object changes only its own copy
— there are no shared-memory races to reason about, and no locks to hold.

Two things are shared rather than copied, because sharing is their point:

- A **bowl** hands both sides a handle to the *same* channel, so a value dropped in
  one pup can be sniffed in another. `sniff` is first-in first-out and blocks until
  a value is available. Any pup may drop or sniff.
- A **socket** ([`howl`](#howl--tcp-sockets-and-http)) is *transferred* when you
  send it explicitly — as a `zoom` argument or a `drop` payload — the pup takes over
  the live connection and the sender's handle becomes closed. (A socket merely
  caught in the globals snapshot or a closure arrives closed instead, so spawning a
  pup never silently steals a listener you are still using.)

A **Pup** and a **Bowl** are opaque values like a Socket: no fields or methods, and
equal only to the very same handle. A pup itself cannot be sent to another pup (a
catchable `TypeError`), and a self-referential value cannot be copied across (a
catchable `ValueError`). Fetching a pup twice is a catchable error — its result can
only be claimed once. If a pup raises, the error travels back and `fetch` re-raises
it with the pup's own type, message, and source location, so `pls`/`oh no` on the
`fetch` catches it exactly as if the call had run locally.

The script exits when its top-level statements finish; it does **not** wait for
pups still running, so `fetch` whatever results you need before the end.

`sniff` never waits for a value that cannot come. Every pup holding the bowl
(through an argument, a capture, or the globals snapshot) counts as a possible
writer until it finishes; once the bowl is empty and every holder but the
sniffers is gone, `sniff` raises a catchable `IOError` (`this bowl is empty and
every writer is gone`), and so do sniffers left waiting only on each other. A pup
still running but never dropping is a holder too, so say "no more" outright with
`close`: drops after it are an `IOError`, values already in the bowl can still be
sniffed, and then `sniff` raises. `close` is idempotent. `sniff(bowl, seconds)`
gives up after `seconds` (a non-negative Int or Float; `0` takes a value only if
one is there) with a catchable `IOError`.

```doge
so pack

such square much n:
    return n * n
wow

# Spawn three pups, then fetch in order — fetch blocks, so output is deterministic.
such pups = []
for n in [2, 3, 4]:
    pups.append(pack.zoom(square, [n]))
for p in pups:
    bark pack.fetch(p)             # 4, 9, 16

# A bowl carries values between pups.
such bowl = pack.bowl()
pack.drop(bowl, "treat")
bark pack.sniff(bowl)              # treat
```

### `json` — JSON parse and emit

Structured-data serialization. `json.parse(text[, opts])` turns a JSON document
into a Doge value; `json.emit(value)` turns a Doge value back into compact JSON
text. The mapping between the two is direct:

| JSON | Doge |
|---|---|
| object | `Dict` (insertion-ordered; a repeated key keeps its last value) |
| array | `List` |
| string | `Str` |
| number | `Int` when it is written with no fraction or exponent, otherwise `Float` (or `Decimal`, see below) |
| `true` / `false` | `Bool` |
| `null` | `none` |

`json.emit` produces the compact form — no spaces, keys in the dict's insertion
order (`{"name":"kabosu","tags":["doge","shibe"]}`). A `Float` is written as `bark`
prints it, so it re-parses as the same `Float`: a whole number keeps its point (`3.0`,
not `3`), and a very large or small one is in exponent form (`1e300`, `2.5e-7`). Only
`Dict`/`List`/`Str`/`Int`/`Float`/`Bool`/`none` have a JSON form: emitting an
object, function, socket, or any other type is a catchable `TypeError`, and a
non-finite `Float` (JSON has no `NaN`/infinity) is a catchable `ValueError`.

`opts` is optional. When given, it is a Dict whose only key is `"numbers"`:
`"float"` (the default) or `"decimal"`. With `{"numbers": "decimal"}`, every number
written with a fraction or exponent parses straight to an exact `Decimal` — its
digits never pass through a `Float` — while a whole number stays an `Int`. That
keeps money and rates from an external API exact end to end. Any other key or
mode is a catchable `ValueError`; a non-Dict `opts` or a non-Str mode is a
catchable `TypeError`. A number past the 32 MiB size limit for one Int or Decimal is a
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
```

### `dson` — DSON parse and emit

DSON — [Doge Serialized Object Notation](https://dogeon.xyz/) — is JSON's shape in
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
identical to [`json`](#json--json-parse-and-emit) (`dson.parse` takes no options —
the `"numbers"` option is `json`-only); the two codecs are interchangeable but for
how the text reads.

```doge
so dson

such doc = {"name": "kabosu", "age": 7, "tags": ["doge", "shibe"]}
bark dson.emit(doc)
# such "name" is "kabosu", "age" is 7, "tags" is so "doge" and "shibe" many wow

such back = dson.parse(dson.emit(doc))
bark back["age"]                     # 7
bark dson.parse("so yes and no and empty many")   # [true, false, none]
```

### `nap` — time and clocks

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

Use `now()` for wall-clock timestamps and `mono()` for benchmarking — `mono()`
never jumps when the system clock is adjusted, so `nap.mono() - start` is a
trustworthy elapsed time. `now()` never fails; a system clock set before the
epoch simply reads back negative.

`stamp` formats to whole-second UTC — `nap.stamp(0)` is `"1970-01-01T00:00:00Z"` —
and `parse` reads RFC 3339 timestamps back to seconds: `"YYYY-MM-DDTHH:MM:SS"`, an
optional fraction of a second (`.5`, `.123456`, any number of digits, kept in the
Float), then the time zone, which is required: `Z` for UTC or a numeric offset
`+HH:MM`/`-HH:MM` (`"2024-05-01T14:00:00+02:00"` is noon UTC). `T` and `Z` may be
lower case, as RFC 3339 allows; a space for the `T`, a missing zone, or an offset
like `+0200` is a catchable `ValueError` that says what is wrong. `parse` also reads
the `+HH:MM:SS` offsets `stamp` writes for historical zones, so everything `stamp`
writes, with or without a zone, reads back to the same instant. The two always
round-trip: `stamp` writes only the years 0000 to 9999 (timestamps -62167219200 to
253402300799), and any other timestamp is a catchable `ValueError`. Every field has
exactly its width (a four-digit year, two digits for the rest), and the date must
exist: `"2024-02-29T00:00:00Z"` parses, `"2023-02-29T00:00:00Z"` does not (nor does
a leap second, `:60`, which Unix time cannot hold). A duration that is negative, non-finite, or absurdly large is a catchable
`ValueError` from `rest` rather than a crash (an Int past the largest Float is an
`Overflow`, as for `float()`), and a timestamp `parse` cannot read
(wrong layout, or a date or time that does not exist) is a catchable `ValueError`
too.

Give `stamp` a zone — an IANA name such as `"Europe/Amsterdam"`,
`"America/New_York"`, or `"UTC"` — and it formats the local time there with the
offset in effect at that instant, DST included:
`nap.stamp(1784116800, "Europe/Amsterdam")` is `"2026-07-15T14:00:00+02:00"`. The
offset is always numeric (`"UTC"` gives `+00:00`; only the one-argument form ends
in `Z`), and widens to `+HH:MM:SS` for the rare historical offsets that are not a
whole minute. `offset` returns that same offset as Int seconds — `3600` in an
Amsterdam winter, `7200` in summer, `-18000` in a New York winter. Fractional
seconds round down exactly as the one-argument `stamp` does. Zone rules come from
the operating system's time-zone database where one is installed, with a copy
bundled into every Doge program as the fallback (so Windows and bare containers
resolve the same names). Because of that, results before 1970 can differ between
machines: some operating systems trim older history (merging zones that only
diverged before 1970), so use zones for current and recent instants, where every
up-to-date database agrees. An unknown zone name is a catchable `ValueError` that
names it, a zone that is not a `Str` is a `TypeError`, and a timestamp whose local
time falls outside the years 0000 to 9999, or that is past 9999-12-30T22:00:00Z
where the zone rules end, is a `ValueError`. `offset` takes any timestamp the zone
rules cover, -377705023201 to 253402207200 (-9999-01-02T01:59:59Z to
9999-12-30T22:00:00Z); any other is a `ValueError` naming that span.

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
```

### `roll` — random numbers and sampling

Rolling dice, picking, shuffling, and drawing samples. The generator is seeded
from the operating system's random source on first use (the clock if there is
none), so every run differs; call `seed` to fix the sequence and make a run
reproducible. It is a fast statistical generator (`xoshiro256**`), and its output
can be predicted from earlier draws: it is **not for secrets**. Use
[`crypto.token`](#crypto--hashing-hmac-and-secure-randomness) for keys, tokens,
and passwords.

| Member | Returns | Meaning |
|---|---|---|
| `seed(n)` | `none` | seed the generator with an Int, so the following draws repeat next run |
| `int(low, high)` | `Int` | a uniform Int in the **inclusive** range `[low, high]`; the bounds may be Ints of any size |
| `float()` | `Float` | a uniform Float in `0.0 <= x < 1.0` |
| `choice(list)` | element | one random element of a non-empty List |
| `shuffle(list)` | `List` | a new List with the same elements in random order |
| `sample(list, k)` | `List` | a new List of `k` elements drawn from distinct positions |

`shuffle` and `sample` return a **new** List and leave their argument untouched —
like every module function, they do not mutate in place (that is what list methods
such as `xs.append` are for). `sample` draws by position, so if the List holds
duplicate values the sample may too, but no position is drawn twice.

`int` with `low` above `high` is a catchable `ValueError` (there is no empty
range), `choice` of an empty List is a `ValueError`, and `sample` needs
`0 <= k <= len(list)` or it is a `ValueError` too — never a crash.

Seeding is per **pup**: `seed` fixes only the calling thread's generator, and a pup
spawned by `pack.zoom` starts from its own freshly seeded stream. A single-threaded
script is fully reproducible after `seed`.

```doge
so roll

roll.seed(42)                        # reproducible from here

bark roll.int(1, 6)                  # a d6 roll, 1..6
bark roll.float() < 1.0              # true — always in [0, 1)
bark roll.choice(["heads", "tails"]) # heads or tails
bark roll.shuffle([1, 2, 3])         # e.g. [3, 1, 2]
bark roll.sample([1, 2, 3, 4, 5], 2) # two distinct picks

pls
    roll.choice([])
oh no err!
    bark err.type                    # ValueError
```

### `chase` — subprocess

Run another program. `chase.run` launches a command, waits for it to finish, and
gives back a Dict of what happened. Both output streams are always captured (the
child never writes to your terminal), and failing to launch the program — a missing
binary, a permission problem — is a catchable `IOError` (`err.type == "IOError"`),
never a crash.

| Member | Returns | Meaning |
|---|---|---|
| `run(cmd, args, stdin)` / `run(cmd, args, stdin, opts)` | `Dict` | run `cmd` with the Str `args`, optionally feeding `stdin`, then give back `{"code": Int, "stdout": Str, "stderr": Str}` |

`cmd` is a Str program name or path; `args` is a `List` of `Str`; `stdin` is a Str
or `Bytes` to feed the program on its standard input, or `none` to feed it nothing.
A wrong type for any of them is a catchable `TypeError`, and a NUL character in
`cmd` or an argument a `ValueError`, all checked before anything is launched. The
program is run directly, never through a shell, so arguments need no quoting.

`opts`, when given, is a Dict with any of these keys (any other is a `ValueError`):

| Key | Meaning |
|---|---|
| `"timeout"` | seconds (Int or Float, above 0) the program may run; past it, the program is killed and `run` raises a catchable `IOError` |
| `"cwd"` | the directory (a Str) to run it in; one that does not exist is an `IOError` |
| `"env"` | a Dict of variables to set (Str values) or remove (`none`) for the program; the rest of your environment is passed on unchanged |
| `"bytes"` | `true` to get `stdout` and `stderr` as `Bytes`, exactly as written |

The result Dict is always `{"code", "stdout", "stderr"}`: `code` is the program's
exit status (`0` on success; on Unix, minus the signal number when a signal killed
it, so `-9` for `kill -9`), and `stdout` and `stderr` are its captured output.
Output that is not valid UTF-8 text is an `IOError` naming the first bad byte, as
with `fetch.read`, unless `"bytes"` is set. Feeding `stdin` to a program that
ignores it (or exits early) is fine. Output is read as it is written, so a program
writing a lot never deadlocks against `run`; without a timeout, `run` waits as long
as the program runs and its output streams stay open (a background process it
started can hold them), so give a `"timeout"` to anything that might not finish.
A timeout stops the program itself, not processes it started.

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
```

### `crypto` — hashing, HMAC, and secure randomness

The security primitives an app needs to authenticate a user: hash a password, sign
a session cookie, mint an unguessable token, and compare a secret without leaking it
through timing. Everything speaks `Bytes` — the natural type for a digest or a key —
and a `Bytes` renders for storage or display with its `.hex()` method. `sha256` and
`hmac_sha256` accept a `Str` (hashed as its UTF-8 bytes) or `Bytes` interchangeably.

| Member | Returns | Meaning |
|---|---|---|
| `sha256(data)` | `Bytes` | the 32-byte SHA-256 digest of a `Str` or `Bytes` |
| `sha512(data)` | `Bytes` | the 64-byte SHA-512 digest of a `Str` or `Bytes` |
| `hmac_sha256(key, data)` | `Bytes` | the 32-byte HMAC-SHA-256 of `data` under `key`; each is a `Str` or `Bytes` |
| `token(n)` | `Bytes` | `n` cryptographically secure random bytes from the operating system, at most 1 MiB (1048576) per call |
| `same(a, b)` | `Bool` | whether two `Str`/`Bytes` are equal, compared in constant time |
| `hash_password(password)` | `Str` | a salted, deliberately slow Argon2id hash of a `Str`/`Bytes` password, to store |
| `verify_password(password, hash)` | `Bool` | whether `password` is the one a stored `hash` was made from |

`token` draws from the operating system's cryptographically secure random source,
so its bytes are unpredictable and independent of `roll` (which is a fast,
predictable generator meant for dice and shuffles, **not** for secrets). A length
`n` that is zero or negative, or above 1 MiB (1048576 bytes), is a catchable
`ValueError` — a key or nonce is tens of bytes, so for more, draw several tokens and
join them with `+`. A wrong type for any argument is a catchable `TypeError`.

Store passwords with `hash_password`, never with `sha256`: a fast digest lets an
attacker who steals the stored hashes test billions of guesses a second.
`hash_password` uses Argon2id (RFC 9106, the first choice of the OWASP password
storage guidance) with OWASP's baseline cost, 19 MiB of memory and 2 passes, so
each guess costs real memory and time; it takes a fraction of a second, by design.
Each call draws a fresh 16-byte salt from the operating system, so hashing the
same password twice gives two different strings. The result is a standard PHC
string, `$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>`, that records the
algorithm, cost, and salt, and other Argon2 libraries read and write the same
format. `verify_password` reads all of that back from the stored string, so a hash
made at another cost, or as Argon2i or Argon2d by another library, still verifies;
it compares in constant time. A `hash` that is not such a string is a catchable
`ValueError`, and one asking for more memory than the machine has is a catchable
`Overflow`.

`same` returns a `Bool` like `==`, but its running time does not depend on *where*
two equal-length secrets first differ, so it does not leak a secret one byte at a
time to an attacker measuring how long the comparison took. Use it to check a signed
cookie or an API key; two values of different length are simply unequal.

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
```

A `so <name>` import that is not a stdlib module resolves to the user file
`<name>.doge` next to the importer; see [SYNTAX.md](SYNTAX.md) §9.
