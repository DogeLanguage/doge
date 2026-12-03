# Doge stdlib — condensed reference

Signatures for every builtin, collection method, and stdlib module member. Names in
doge-speak are unguessable, so look them up here rather than inventing them. This
mirrors `docs/STDLIB.md`; read that for full semantics and edge cases. Every failure
below is a **catchable** error (`pls`/`oh no`), never a crash.

## Builtins (always in scope, no import)

| Call | Returns / meaning |
|---|---|
| `len(x)` | char count of Str, byte count of Bytes, element count of List/Dict |
| `str(x)` | Str (the display form `bark` prints) |
| `int(x)` | Int: parse any-size whole from Str (past 32 MiB → `Overflow`); truncate Float/Decimal toward zero (NaN → `ValueError`, ±inf → `Overflow`, as in `nerd.floor`/`ceil`/`round`); Bool→0/1 |
| `float(x)` | Float (an Int/Decimal past ~1.8e308 → `Overflow`; a Str reads any number literal (`"2.5e-3"`), signed, and IEEE `"inf"`, `"nan"`; `"1e999"` → inf) |
| `dec(x)` | exact Decimal from Str/Int; from Float via its shortest decimal form (past 32 MiB written out in full, e.g. `dec("1e999999999")` → `Overflow`) |
| `bytes(x)` | Bytes: UTF-8-encode a Str, or a List of Ints 0–255; a Bytes is returned unchanged |
| `range(n)` / `range(a, b)` | List of Ints `0…n-1` or `a…b-1` (bounds must be Ints; a span too big for memory → `Overflow`) |
| `gib()` / `gib("prompt")` | read one input line as Str (prompt printed first, no newline); `none` at EOF |

## List methods (call on the value: `xs.append(1)`)

| Method | Returns | Meaning |
|---|---|---|
| `append(item)` | `none` | add to end |
| `pop()` | element | remove+return last (empty is an error) |
| `insert(i, item)` | `none` | insert before `i` (neg ok; `i == len()` appends) |
| `remove(item)` | `none` | remove first equal (not found is an error) |
| `index_of(item)` | `Int` | index of first equal (not found is an error) |
| `contains(item)` | `Bool` | any element equal |
| `sort()` / `sort(key)` | `none` | in place, stable; `key` is any function value, called once per element. Keys all numbers (no Decimal beside a Float), all Strs, all Bytes, or all Lists (item by item, prefix first). Descending: sort, then `reverse()` |
| `reverse()` | `none` | in place |
| `clear()` | `none` | remove all |

## Dict methods

| Method | Returns | Meaning |
|---|---|---|
| `keys()` / `values()` | `List` | in insertion order |
| `items()` | `List` | one `[key, value]` List per entry |
| `has(key)` | `Bool` | key present |
| `remove(key)` | value | remove+return (missing is an error) |
| `clear()` | `none` | remove all |

Dicts are insertion-ordered; `for k in d` walks keys in that order. Methods called on
the value are fine; a **bound method taken as a value** (`such push = xs.append`) is
first-class and mutates `xs` when called.

## Bytes methods

`hex()` → lowercase hex Str · `b64()` → standard base64 Str (RFC 4648, padded) ·
`b64url()` → URL-safe base64 Str (`-_`, unpadded) ·
`decode()` → UTF-8 Str (invalid UTF-8 is a `ValueError`).
`find(needle[, start])` → Int byte offset or `-1` · `split(sep)` → List of Bytes
(empty `sep` is a `ValueError`) · `contains(needle)` → Bool. `needle`/`sep` are Bytes.
`b[i]` is an Int 0–255; `len(b)` counts bytes; slicing yields Bytes.

## Str methods

`from_b64()` / `from_b64url()` / `from_hex()` → Bytes, decoding the Str (the inverse of Bytes
`b64()` / `b64url()` / `hex()`; `from_b64url` takes it with or without padding); malformed or
non-canonical input is a catchable `ValueError`. These are the only Str methods — every other
string transform lives in the `strings` module.

## Modules (import with `so <name>`)

### `nerd` — math (there is no `math` module)
`abs`, `sqrt`, `floor`, `ceil`, `round`, `min`, `max`, `pow`, `log(x[, base])`, `exp`, `sin`, `cos`,
`tan`, `asin`, `acos`, `atan`, `atan2(y, x)`, `isnan`, `isinf`; constants `nerd.pi`, `nerd.e`, `nerd.inf`,
`nerd.nan`. Trig is in radians; a domain error (`log(0)`, `asin(2)`, `sin(inf)`, `sqrt(-1)`) → `ValueError`.

### `strings`
`beeg` (UPPER), `smoll` (lower), `trim`, `split(s, sep)`, `join(list, sep)`,
`contains(s, sub)`, `index(s, sub)` → Int char offset or `-1`, `replace(s, old, new)`.

### `hunt` — regex (pattern is arg 1, text is arg 2; both Str)
`test(pat, text)`→Bool · `find(pat, text)`→Str|none · `find_all(pat, text)`→List ·
`groups(pat, text)`→List|none (group 0 = whole match) · `replace(pat, text, repl)`→Str
(`$1`, `${name}` backrefs; `$1x` names group `1x`, so write `"$\{1}x"`; an unknown group → `ValueError`).
Write `\\d`/`\\w` in Doge string literals. Bad pattern → `ValueError` naming the problem and its character.

### `fetch` — files, dirs, paths
`read(path)`→Str · `write(path, text)` · `append(path, text)` · `read_bytes(path)`→Bytes ·
`write_bytes(path, bytes)` · `exists(path)`→Bool · `delete(path)` · `list(path)`→List (sorted) ·
`make_dir(path)` · `remove_dir(path)` · `rename(from, to)` · `copy(from, to)` ·
`stat(path)`→Dict `{size, modified, is_dir}` · `join(a, b)`→Str · `basename(path)`→Str · `ext(path)`→Str.
OS failures are `IOError`; `join`/`basename`/`ext` are pure string ops. `write`/`write_bytes` replace atomically.

### `env`
`args()`→List of Str (script args, program name excluded) · `get(name)`→Str|none (unset → none).

### `howl` — TCP sockets + HTTP client
`listen(host, port)`→Socket (port 0 = OS-chosen) · `connect(host, port[, secs])`→Socket ·
`accept(listener[, secs])`→Socket (timeout → `IOError`) · `port(sock)`→Int · `peer(sock)`→`{host: Str, port: Int}` ·
`send(conn, text)` · `send_bytes(conn, bytes)` ·
`recv(conn, max)`→Str|none · `recv_bytes(conn, max)`→Bytes|none · `recv_line(conn[, max])`→Str|none ·
`set_timeout(conn, secs)` (`none` clears) · `close(sock)` ·
`get(url)`→`{status, body, headers}` · `post(url, body)`→`{status, body, headers}` ·
`request(method, url[, opts])`→`{status, body, headers}`.
Network failures are `IOError`, a malformed URL a `ValueError`; a non-2xx HTTP response is a normal Dict.
Response `headers` keys are lowercased. `request` `method` is `GET`/`POST`/`PUT`/`PATCH`/`DELETE`/`HEAD`/`OPTIONS`
(else `ValueError`); optional `opts` Dict takes `"headers"` (Str→Str), `"body"` (Str→UTF-8 or Bytes→raw),
`"timeout"` (secs, default 30), `"max_bytes"` (default 10 MiB), `"bytes": true` (body as Bytes);
other key or a bad header (CR/LF, non-token name) → `ValueError`. Repeated headers join with `, `;
`set-cookie` is a List. Proxy env vars (`HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`) are honoured.
`recv_line` `max` caps the line content in bytes (terminator excluded); a longer line → `IOError`, read stops at the cap
(treat the connection as unusable); omitted → no cap.
`send_bytes`/`recv_bytes` carry raw `Bytes` with no UTF-8 check — for binary bodies/uploads.
Raw TCP reads block forever unless `set_timeout` is set; then a read with no data for `secs` → `IOError`
(per wait for data, not per call); after a timeout, close the conn. Zero/negative/non-finite `secs` → `ValueError`.

### `pack` — threads (pups) and channels (bowls)
`zoom(f, args)`→Pup (runs `f(args…)` on a new thread) · `fetch(pup)`→result (blocks; re-raises the pup's error) ·
`bowl()`→Bowl · `drop(bowl, value)` · `sniff(bowl[, secs])`→value (blocks, FIFO) · `close(bowl)`.
`sniff` raises `IOError` on timeout, or when empty and closed or no writer is left.
Each pup gets a deep copy of args/captures/top-level snapshot — no shared mutable state; a bowl is shared.
`fetch` a pup only once. The script does not wait for un-fetched pups at exit.

### `json` / `dson` — serialize
`parse(text)`→Doge value · `emit(value)`→Str (compact). Maps object↔Dict, array↔List,
number↔Int|Float, null↔none. Unserializable value or bad input → `TypeError`/`ValueError`.
`json.parse(text, {"numbers": "decimal"})` reads fractions/exponents as exact Decimal (ints stay Int) — use it for money.
Parse errors name a character offset; JSON rejects leading zeros (`01`).
`dson` is the same shape in doge-speak (objects `such … wow`, arrays `so … many`, `yes`/`no`/`empty`, octal numbers).

### `nap` — time (seconds as Float)
`now()`→Float (Unix epoch, UTC) · `mono()`→Float (monotonic; use differences for benchmarking) ·
`rest(seconds)` (sleep) · `stamp(secs)`→ISO-8601 UTC Str (`…Z`) ·
`stamp(secs, zone)`→local ISO-8601 Str in an IANA zone (`"Europe/Amsterdam"`), numeric offset
(`+01:00`; `"UTC"` gives `+00:00`) · `offset(secs, zone)`→Int seconds east of UTC (DST-aware) ·
`parse(text)`→Float (RFC 3339: `Z` or `±HH:MM` required, optional `.fraction`). Unknown zone, or a stamp year outside 0000-9999 → catchable `ValueError`. Pre-1970 zone results can differ by OS.

### `roll` — random
`seed(n)` · `int(low, high)`→Int (inclusive, any size) · `float()`→Float in `[0,1)` · `choice(list)`→element ·
`shuffle(list)`→new List · `sample(list, k)`→new List of k distinct positions.
Seeding is per-pup; `shuffle`/`sample` return new lists (don't mutate). Not for secrets: use `crypto.token`.

### `chase` — subprocess
`run(cmd, args, stdin[, opts])`→`{code, stdout, stderr}`. `cmd` is a Str, `args` a List of Str (no shell),
`stdin` a Str, Bytes, or `none`. `opts`: `"timeout"` (secs; kill + `IOError`), `"cwd"`, `"env"` (Dict merged in;
`none` removes), `"bytes": true` (output as Bytes). Launch failure or non-UTF-8 text output → `IOError`.

### `crypto` — hashing, HMAC, secure random, constant-time compare
`sha256(data)`→Bytes (32) · `sha512(data)`→Bytes (64) · `hmac_sha256(key, data)`→Bytes (32) ·
`token(n)`→Bytes (n secure random) · `same(a, b)`→Bool (constant-time) ·
`hash_password(pw)`→Str (Argon2id PHC string, salted, slow on purpose; store this, never a sha256) ·
`verify_password(pw, hash)`→Bool (bad hash string → `ValueError`). `data`/`key`/`a`/`b` are Str (hashed as UTF-8) or Bytes.
Render a digest with `.hex()`. `token(n)` uses the OS CSPRNG (not `roll`); `n <= 0` or `n > 1048576` (1 MiB) → `ValueError`. Wrong types → `TypeError`.
