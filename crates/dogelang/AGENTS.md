# dogelang

**The user's terminal experience.** The `doge` binary (published to crates.io as `dogelang`).
Subcommands, caching, install hints. No language semantics here.

## Layout

- `main.rs`: hand-rolled argument dispatch for every subcommand
  ([list](../../docs/CLI.md#commands)); `lsp` calls `doge-lsp`, and the `DOGE_INTERP` env runs a file
  through `doge-interp`.
- `new.rs`: the `doge new` scaffold. `test.rs`: `doge test` discovery and runs on the interpreter.
  `repl.rs`: the interactive loop.
- `deps.rs`: finds the project above a script, fetches git dependencies into `<cache>/deps`, and pins
  them in `doge.lock`.
- `cache.rs`: build cache, keyed on crate version + `DOGE_RUNTIME_HASH` (from the crate-root
  `build.rs`: the non-test `doge-runtime` source) + a hash of the embedded script lockfile + hashes of
  the generated Rust and the generated `Cargo.toml` (`BuildInputs`). Nothing to bump by hand when
  codegen changes.
- `src/fnv.rs`: FNV-1a, shared by `cache.rs`, `deps.rs`, and the crate-root `build.rs` (via `#[path]`).
- `src/runtime_hash.rs`: the `DOGE_RUNTIME_HASH` digest (each file's relative path and contents,
  length-framed) for the crate-root `build.rs`; compiled into the binary only for its tests.
- `src/build.rs`: cargo build glue; writes the embedded `Cargo.lock` into every generated crate.
- `src/rust_version.rs`: before a build, refuses a `rustc` older than the workspace
  `rust-version` (`CARGO_PKG_RUST_VERSION`) with a setup error, never a bug report.
- `src/script_lock.rs`: finds the tested `Cargo.lock` for the crate-root `build.rs` to embed (packaged
  crate root, else the workspace root); compiled into the binary only for its tests.
- `DOGE_TEST_PANIC`: test-only seam, honoured only in debug builds: `main` panics right after
  installing the panic hook so `tests/cli/errors.rs` can assert the bug report.

## Rules specific to this crate

- **Rust never leaks** (root rule 11): no rustc output, Rust type names, or Rust panics reach the user.
  A rustc rejection or a panic from generated code is a compiler bug — report it as one
  (`very bug. much sorry.`, exact text in `docs/ERRORS.md`), never raw. `main` installs
  `doge_runtime::report_panics_as_bugs` before anything else.
- CLI behaviour changes update `docs/CLI.md` and the **writing-doge** skill in the same change (rule 3).
- Cache keys must stay honest: anything that changes generated output must change the salt, or stale
  binaries get served.
