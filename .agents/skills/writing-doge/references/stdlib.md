# Doge stdlib — condensed reference

Every builtin, method, and module member: look names up here, never guess them.
`docs/STDLIB.md` has the full semantics. Every failure below is a **catchable** error.

## Builtins (always in scope, no import)

| Call | Returns / meaning |
|---|---|
| `len(x)` | char count of Str, byte count of Bytes, element count of List/Dict/Set/Range |
| `str(x)` | Str (the display form `bark` prints) |
| `int(x)` / `int(text, base)` | Int of any size; Float/Decimal truncate toward zero (NaN → `ValueError`, ±inf → `Overflow`); Bool→0/1. `base` 2–36, digits only: `int("ff", 16)` → 255 |
| `float(x)` | Float (past ~1.8e308 → `Overflow`; reads `"2.5e-3"`, `"inf"`, `"nan"`) |
| `dec(x)` | exact Decimal; a Float via its shortest form (inf → `Overflow`, NaN → `ValueError`). `int`/`float`/`dec` of a Str allow `_` between digits (`"1_000"`) |
| `bytes(x)` | Bytes: UTF-8-encode a Str, or a List of Ints 0–255 |
| `char(n)` | one-char Str for code point `n` |
| `range(n)` / `range(a, b[, step])` | lazy **Range**, not a List: `for`/`len`/`in`/`r[i]`/`r[a:b]`; `list(r)` makes a List |
| `gib()` / `gib("prompt")` | read one input line as Str (prompt printed first, no newline); `none` at EOF |
| `set()` / `set(items)` | a new Set of the distinct elements, first-seen order |
| `list(items)` / `sorted(items, key = f, reverse = true)` | new List / new sorted List |
| `type(x)` / `isa(x, Class)` | type name (`"Int"`, an object's class) / object of Class or subclass |
| `sum(items)` / `min(items, key = f)` / `max(…)` | numbers from `0` / first smallest, largest (empty → `ValueError`) |
| `enumerate(items, start = 0)` / `zip(xs, ys, …)` | `[i, x]` pairs / `[x, y]` rows to the shortest |

`items`: anything `for` walks. Optional parameters (builtins, stdlib, methods) take keywords.

## List methods (call on the value: `xs.append(1)`)

| Method | Returns | Meaning |
|---|---|---|
| `append(item)` / `extend(items)` | `none` | add one / every element of an iterable |
| `pop(index = -1)` | element | remove+return at `index` (bad/empty → error) |
| `insert(i, item)` | `none` | insert before `i` (neg ok; `i == len()` appends) |
| `remove(item)` | `none` | remove first equal (not found is an error) |
| `index_of(item[, start])` | `Int`/`none` | first equal at/after `start`; `none` if absent |
| `contains(item)` / `count(item)` | `Bool` / `Int` | any / how many equal |
| `sort(key = none, reverse = false)` | `none` | stable; keys all numbers (no Decimal with Float), Strs, Bytes, or Lists. `reverse = true`: descending |
| `reverse()` / `clear()` / `copy()` | `none` / `none` / `List` | in place / remove all / shallow copy |
| `join(sep)` | `Str` | Str items joined by `sep` (default `""`) |

Every search (List, Str, Bytes) is `index_of`, `none` when absent: test `== none`, never `-1`.
Optional arguments go by position or name. `<` on two Lists follows the `sort` order.

## Dict methods

`keys()` `values()` `items()` (insertion order) · `has(k)` · `get(k, default = none)` ·
`pop(k[, default])` · `copy()` · `update(d)` · `clear()`. `remove(k)` is deprecated: use `pop(k)`.

## Set methods

`{1, 2}`, `set()` (`{}` is a Dict): `add(x)` `remove(x)` `clear()` `copy()` `is_subset(s)`,
`| & - ^`, no indexing. Keys/elements: Int, Str, Bool, `none`.

## Bytes methods

`hex()` → lowercase hex Str · `b64()` / `b64url()` → base64 Str (padded / URL-safe unpadded) ·
`decode()` → UTF-8 Str (invalid → `ValueError`).
`index_of(needle[, start])` → Int byte offset or `none` · `split(sep)` → List of Bytes
(empty `sep` is a `ValueError`) · `contains(needle)` → Bool. `needle`/`sep` are Bytes.
`b[i]` is an Int 0–255; `len(b)` counts bytes; slicing yields Bytes.

## Str methods (no `contains`: write `sub in s`)

`split()` (whitespace, no empties) / `split(sep)` (empties kept) · `lines()` · `trim()` /
`trim_start()` / `trim_end()` · `starts_with(p)` / `ends_with(s)` · `index_of(sub[, start])` →
char offset or `none` · `count(sub)` · `replace(old, new)` · `upper()` / `lower()` ·
`pad_start(w[, fill])` / `pad_end(…)` / `center(…)` · `code()` (one char → Int) · `is_digit()` (ASCII)
/ `is_alpha()` / `is_alnum()` / `is_space()` / `is_upper()` / `is_lower()` (non-empty, every char) ·
`from_b64()` / `from_b64url()` / `from_hex()` → Bytes (malformed → `ValueError`). Empty
`sep`/`sub`/`old` → `ValueError`.

## Modules (import with `so <name>`)

### `nerd` — math (there is no `math` module)
`abs`, `sqrt`, `floor`, `ceil`, `round(x[, digits])`, `min`/`max` (deprecated), `pow`, `log(x[, base])`, `exp`, `sin`, `cos`,
`tan`, `asin`, `acos`, `atan`, `atan2(y, x)`, `isnan`, `isinf`; constants `nerd.pi`, `nerd.e`, `nerd.inf`,
`nerd.nan`. Trig is in radians; a domain error (`log(0)`, `asin(2)`, `sin(inf)`, `sqrt(-1)`) → `ValueError`.

### `strings` (deprecated: warns)
`beeg`/`smoll`→`s.upper()`/`s.lower()` · `trim`/`split`/`replace`→the Str method · `join`→`parts.join(sep)`
· `contains`→`sub in s` · `index`→`s.index_of(sub)` (`none`, not `-1`).

### `hunt` — regex (pattern is arg 1, text is arg 2; both Str)
`test(pat, text)`→Bool · `find(pat, text)`→Str|none · `find_all(pat, text)`→List ·
`groups(pat, text)`→List|none (group 0 = whole match) · `replace(pat, text, repl)`→Str
(`$1`, `${name}` backrefs; write `"$\{1}x"` for group 1 then `x`).
Write `\\d`/`\\w` in Doge string literals. Bad pattern → `ValueError`.

### `fetch` — files, dirs, paths
`read(path)`→Str · `write(path, text)` · `append(path, text)` · `read_bytes(path)`→Bytes ·
`write_bytes(path, bytes)` · `exists(path)`→Bool · `delete(path)` · `list(path)`→List (sorted) ·
`make_dir(path)` · `remove_dir(path)` · `rename(from, to)` · `copy(from, to)` ·
`stat(path)`→Dict `{size, modified, is_dir}` · `join(a, b)`→Str · `basename(path)`→Str · `ext(path)`→Str.
OS failures are `IOError`; `join`/`basename`/`ext` are pure string ops. `write`/`write_bytes` replace atomically.

### `env`
`args()`→List of Str · `get(name)`→Str|none · `exit(code = 0)` · `whine(x)` (stderr line) ·
`slurp()`→Str (all remaining stdin).

### `howl` — TCP sockets + HTTP client
`listen(host, port)`→Socket (port 0 = OS-chosen) · `connect(host, port[, secs])`→Socket ·
`accept(listener[, secs])`→Socket (timeout → `IOError`) · `port(sock)`→Int · `peer(sock)`→`{host: Str, port: Int}` ·
`send(conn, text)` · `send_bytes(conn, bytes)` ·
`recv(conn, max)`→Str|none · `recv_bytes(conn, max)`→Bytes|none · `recv_line(conn[, max])`→Str|none ·
`set_timeout(conn, secs)` (`none` clears) · `close(sock)` ·
`get(url)`→`{status, body, headers}` · `post(url, body)`→`{status, body, headers}` ·
`request(method, url[, opts])`→`{status, body, headers}`.
Network failures and timeouts are `IOError`, a bad URL a `ValueError`; a non-2xx response is a normal Dict.
Response `headers` keys are lowercase (`set-cookie` a List). `opts`: `"headers"`, `"body"` (Str or Bytes),
`"timeout"` (secs, default 30), `"max_bytes"` (10 MiB), `"bytes": true`; another key or a bad header →
`ValueError`. Reads block unless `set_timeout` (then `IOError`: close the
conn); a `recv_line` past `max` is an `IOError` too.

### `pack` — threads (pups) and channels (bowls)
`zoom(f, args)`→Pup (runs `f(args…)` on a new thread) · `fetch(pup)`→result (blocks; re-raises the pup's error) ·
`bowl()`→Bowl · `drop(bowl, value)` · `sniff(bowl[, secs])`→value (blocks, FIFO) · `close(bowl)`.
`sniff` raises `IOError` on timeout, or when empty and closed or no writer is left.
Each pup gets a deep copy of args/captures and the globals its code names; a bowl is shared.
Fetch a pup once; exit does not wait for un-fetched pups.

### `json` / `dson` — serialize
`parse(text)`→Doge value · `emit(value)`→Str (compact). Maps object↔Dict, array↔List,
number↔Int|Float, null↔none. Unserializable value (a Set, a non-Str key) or bad input → `TypeError`/`ValueError`.
`json.parse(text, {"numbers": "decimal"})` reads fractions as exact Decimals (for money).
`dson`: the same shape in doge-speak.

### `nap` — time (seconds as Float)
`now()`→Float (Unix epoch, UTC) · `mono()`→Float (monotonic, for timing) ·
`rest(seconds)` (sleep) · `stamp(secs)`→ISO-8601 UTC Str (`…Z`) ·
`stamp(secs, zone)`→local ISO-8601 Str in an IANA zone (`"Europe/Amsterdam"`) ·
`offset(secs, zone)`→Int seconds east of UTC · `parse(text)`→Float (RFC 3339). Unknown zone or a year outside 0000-9999 → `ValueError`.

### `roll` — random
`seed(n)` · `int(low, high)`→Int (inclusive, any size) · `float()`→Float in `[0,1)` · `choice(list)`→element ·
`shuffle(list)`→new List · `sample(list, k)`→new List of k distinct positions.
Seeding is per-pup. Not for secrets: use `crypto.token`.

### `chase` — subprocess
`run(cmd, args, stdin[, opts])`→`{code, stdout, stderr}`. `cmd` is a Str, `args` a List of Str (no shell),
`stdin` a Str, Bytes, or `none`. `opts`: `"timeout"` (secs; kill + `IOError`), `"cwd"`, `"env"` (Dict merged in;
`none` removes), `"bytes": true` (output as Bytes). Launch failure or non-UTF-8 text output → `IOError`.

### `crypto` — hashing, HMAC, secure random, constant-time compare
`sha256(data)`→Bytes (32) · `sha512(data)`→Bytes (64) · `hmac_sha256(key, data)`→Bytes (32) ·
`token(n)`→Bytes (n secure random) · `same(a, b)`→Bool (constant-time) ·
`hash_password(pw)`→Str (salted Argon2id) ·
`verify_password(pw, hash)`→Bool (bad hash → `ValueError`). Inputs are Str (UTF-8) or Bytes; `.hex()` renders.
`token(n)`: OS CSPRNG, `n` in 1..1048576.
