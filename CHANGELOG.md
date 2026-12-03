# Changelog

All notable changes to Doge are recorded here. The format follows
[Keep a Changelog 1.1](https://keepachangelog.com/en/1.1.0/), and Doge uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0 a minor release may break
programs; every such change is marked **Breaking** with what to do instead. Releases up to 0.3.6
are described on the [GitHub releases page](https://github.com/DogeLanguage/doge/releases).

## [Unreleased]

### Added

- Every compile error in one run: the lexer, parser, and checker recover after an error, so
  `doge check`, `bark`, `build`, `test`, the REPL, and the language server report every problem in
  file and position order (one per statement, nothing from a block whose header is broken). A text
  report stops after 20 errors with a note counting the rest; `--format json` lists them all.
- Warnings (`W` codes) for code that can never run, an unused import, and an unused local variable;
  they print to stderr and never fail a run. `doge check --deny-warnings` fails on one.
- "Did you mean" hints for misspelt names, builtins, module members, `super` methods, parents, and
  keywords, and doge spellings for another language's syntax (`print(x)`, `&&`, `else if`, `x++`,
  `null`, `try:`, `function f(x):`, `=` in a condition, a trailing `;`, …). A fix that is one edit
  is shown as the corrected line and carried in the JSON output as a `suggestion`.
- An unknown name used before its declaration, or declared in another function, points at that
  declaration instead of suggesting to declare it.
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

### Changed

- **Breaking:** a decimal Int with a leading zero (`010`) is a compile error naming both readings;
  write `0o10` or `10`. A number glued to a keyword (`1if`) is an error too; put a space between.
- The front-end API returns every diagnostic: `parse`, `load`, and `format` fail with
  `Diagnostics`, and `check`, `check_program`, and `check_snippet` return them (errors and warnings).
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
- The `doge` binary is built with integer overflow checks on.
- Library crates (`doge-runtime`, `doge-compiler`, `doge-interp`, `doge-lsp`) are internal parts
  of the `doge` CLI with no stable API. `doge_interp::run_program` is replaced by `Interp::run`,
  and `Diagnostic.headline` is a `&'static str`.

### Fixed

- An escape inside a string nested two or more `{…}` holes deep (`"{"{"q\"q"}"}"`) lexes.
- A `while` followed by `else` says loops have no `else` instead of asking for a value.
- A panic anywhere in `doge` or a program it built is reported as a doge bug, never as raw Rust.
- `howl.recv` respects `max_bytes` for text it already buffered.
- Repeating an empty Str or List by a huge count returns at once instead of hanging.
- A DSON number with a very long exponent reads as infinity or zero instead of overflowing.
- The interpreter runs the right body for nested functions that share a name.
- `doge.lock` values with quotes or backslashes are written escaped.
- The build cache is keyed on the generated Rust and its manifest, so a runtime change rebuilds.

### Security

- Updated `rustls`, `rustls-webpki`, `webpki-roots` and `url` past RUSTSEC-2026-0285,
  RUSTSEC-2026-0346, RUSTSEC-2026-0348, RUSTSEC-2026-0349, RUSTSEC-2026-0381, RUSTSEC-2026-0382 and
  RUSTSEC-2026-0592 (TLS handshake and certificate checks used by `howl`).

[Unreleased]: https://github.com/DogeLanguage/doge/compare/v0.3.6...HEAD
