# Doge How-to Guides

Short recipes for common tasks. Each one shows a way that works and links to the reference that
owns the details: [SYNTAX.md](SYNTAX.md) for the language, [STDLIB.md](STDLIB.md) for builtins and
modules, [CLI.md](CLI.md) for the `doge` command, [PACKAGING.md](PACKAGING.md) for projects. New to
Doge? Start with [TUTORIAL.md](TUTORIAL.md).

| Task | Recipe |
| --- | --- |
| Files | [Read a file line by line](#read-a-file-line-by-line) |
| Data | [Parse and write JSON](#parse-and-write-json) |
| Network | [Make an HTTP request](#make-an-http-request) |
| Processes | [Run a command](#run-a-command) |
| Errors | [Handle errors with your own error class](#handle-errors-with-your-own-error-class) |
| Collections | [Sort by a key](#sort-by-a-key) |
| Text | [Format numbers](#format-numbers) |
| Testing | [Write a test](#write-a-test) |
| Building | [Build a binary for another platform](#build-a-binary-for-another-platform) |
| Packages | [Use a git dependency](#use-a-git-dependency) |
| Concurrency | [Run work in parallel with pups](#run-work-in-parallel-with-pups) |

## Read a file line by line

```doge
so fetch

fetch.write("shibes.txt", "kabosu\ncheems\nwalter\n")

for number, line in enumerate(fetch.read("shibes.txt").lines(), start = 1):
    bark "{number}: {line}"
wow
```

`fetch.read` returns the whole file as one Str and `lines()` splits it at each `\n` or `\r\n`,
without a final empty line. A missing or unreadable file is a catchable `IOError`; wrap the read in
`pls`/`oh no` to handle it. For binary data use `fetch.read_bytes`. Standard input works the same
way: `env.slurp().lines()`, or `gib()` for one line at a time.
Reference: [`fetch`](STDLIB.md#fetch-file-io), [Str methods](STDLIB.md#str-methods).

## Parse and write JSON

```doge
so json

such dog = json.parse("\{\"name\": \"kabosu\", \"tricks\": [\"sit\", \"stay\"]}")
bark dog["tricks"][0]                # sit

dog["age"] = 18
bark json.emit(dog)                  # {"name":"kabosu","tricks":["sit","stay"],"age":18}
wow
```

A JSON object becomes a Dict, an array a List, and `null` is `none`; `json.emit` turns them back
into compact text. In a string literal `{` opens a hole, so JSON written inline needs `\{`; text
read from a file or the network needs nothing. Malformed input is a catchable `ValueError` naming
where it stopped. Pass `{"numbers": "decimal"}` to read fractions as exact Decimals.
Reference: [`json`](STDLIB.md#json-json-parse-and-emit).

## Make an HTTP request

```doge
so howl
so json

such page = howl.get("https://example.com")
bark page["status"]

such reply = howl.request("POST", "https://httpbin.org/post", {
    "headers": {"Content-Type": "application/json"},
    "body": json.emit({"name": "kabosu"}),
})
if reply["status"] == 200:
    bark json.parse(reply["body"])["json"]["name"]
wow
```

Every call returns a Dict with `status`, `body`, and `headers`. A non-2xx status is an ordinary
answer to check, not an error; only a network, TLS, or timeout failure raises a catchable
`IOError`. Reference: [`howl`](STDLIB.md#howl-tcp-sockets-and-http) (headers, proxies, limits,
raw sockets).

## Run a command

```doge
so chase

such result = chase.run("git", ["--version"], none)
if result["code"] == 0:
    bark result["stdout"].trim()
else:
    bark "git failed: {result["stderr"]}"
wow
```

`chase.run(cmd, args, stdin)` runs a program directly, never through a shell, so arguments need no
quoting. It waits for the program and returns its exit `code`, `stdout`, and `stderr`. A program
that cannot start is a catchable `IOError`. A fourth argument sets a timeout, a working directory,
or environment variables. Reference: [`chase`](STDLIB.md#chase-subprocess).

## Handle errors with your own error class

```doge
many ConfigError much Error:
    such init much key:
        super.init("the config needs a value for {key}")
        self.key = key
    wow
wow

such setting much config, key:
    if key not in config:
        bonk ConfigError(key)
    return config[key]
wow

pls
    bark setting({"port": 8080}, "host")
oh no err!
    if isa(err, ConfigError):
        bark "missing {err.key}: {err}"
    else:
        bonk err
anyway
    bark "config checked"
wow
```

An error class inherits `Error` (or a built-in kind such as `ValueError`), and `super.init(message)`
sets its message. `isa(err, ConfigError)` catches that class and any class inheriting it; `bonk err`
re-raises everything else unchanged. `anyway` runs on every way out. Reference:
[SYNTAX.md](SYNTAX.md#7-error-handling).

## Sort by a key

```doge
such dogs = [
    {"name": "kabosu", "age": 18},
    {"name": "walter", "age": 1},
    {"name": "cheems", "age": 4},
]

such youngest_first = sorted(dogs, key = much d: d["age"])
bark [d["name"] for d in youngest_first]          # ["walter", "cheems", "kabosu"]

dogs.sort(key = much d: d["name"], reverse = true)
bark dogs[0]["name"]                               # walter
bark max(dogs, key = much d: d["age"])["name"]      # kabosu
wow
```

`sorted` returns a new List and `xs.sort` sorts in place; both take a `key` function and
`reverse = true`, and both are stable, so equal keys keep their order. To sort by two things, return
a List from the key, which compares item by item: `key = much d: [d["age"], d["name"]]`.
Reference: [Sorting](STDLIB.md#sorting).

## Format numbers

```doge
such price = 1234.5
bark "{price:,.2f}"                  # 1,234.50
bark "{0.257:.1%}"                   # 25.7%
bark "{7:03}"                        # 007
bark "{42:>6}|"                      #     42|
bark "{255:x}"                       # ff
bark dec("19.99") * 3                # 59.97
wow
```

A format spec goes after `:` inside a hole: fill and alignment, sign, width, `,` grouping,
precision, and a type (`f`, `e`, `%`, `x`, `o`, `b`). Use a Decimal (`dec("19.99")`) for money, so
cents never round. Reference: format specs in [SYNTAX.md](SYNTAX.md#3-literals-and-types),
[Decimal](STDLIB.md#decimal).

## Write a test

Put tests in a file named `test_<something>.doge`; every top-level function whose name starts with
`test` and takes no arguments is one test.

```doge
such slugify much title:
    return title.lower().trim().replace(" ", "-")
wow

such test_slugify_lowers_and_joins:
    amaze slugify(" Much Wow ") == "much-wow"
wow

such test_slugify_keeps_a_word:
    amaze slugify("doge") == "doge", "a single word stays as it is"
wow
wow
```

```sh
doge test                    # every test_*.doge in the project
doge test --filter slugify   # only the tests whose name contains "slugify"
```

`amaze cond, message` fails the test when `cond` is falsy. To test code in a module, import it in
the test file with `so`. Reference: [Testing](CLI.md#testing).

## Build a binary for another platform

```sh
rustup target add x86_64-pc-windows-gnu
doge build --target x86_64-pc-windows-gnu
```

`--target` takes a Rust target triple that is installed in your Rust toolchain; without it,
`doge build` builds for the machine it runs on. Building for another operating system can also need
that platform's linker. Reference: [CLI.md](CLI.md#commands).

## Use a git dependency

Add the package to `[dependencies]` in your project's `doge.toml`, under the name you import it by:

```toml
[dependencies]
shapes = { git = "https://github.com/example/doge-shapes", tag = "v1.2.0" }
```

```doge fragment
so shapes

bark shapes.area(3)
wow
```

The next `doge bark`, `build`, `check`, or `test` fetches it and pins the exact commit in
`doge.lock`; commit that file. A pinned commit stays until `doge update` (or `doge update shapes`)
resolves the `tag`, `branch`, or `rev` again, and `--locked` makes CI fail instead of changing the
lockfile.
Reference: [Dependencies](PACKAGING.md#dependencies).

## Run work in parallel with pups

```doge
so pack

such sum_to much n:
    such total = 0
    for i in range(n + 1):
        total += i
    return total
wow

such pups = [pack.zoom(sum_to, [n]) for n in [1000, 2000, 3000]]
bark [pack.fetch(pup) for pup in pups]      # [500500, 2001000, 4501500]

such bowl = pack.bowl()
such worker much bowl, name:
    pack.drop(bowl, "{name} is done")
wow
pack.fetch(pack.zoom(worker, [bowl, "kabosu"]))
bark pack.sniff(bowl)                       # kabosu is done
wow
```

`pack.zoom(f, args)` runs `f` on its own thread (a pup) and `pack.fetch` waits for its result, or
re-raises its error. A pup gets copies of what it uses, so pups never share memory; a bowl
(`pack.bowl`, `drop`, `sniff`, `close`) is the channel they pass values over. Reference:
[`pack`](STDLIB.md#pack-threads-and-channels).
