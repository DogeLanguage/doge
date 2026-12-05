# dogelang

**The user's terminal experience.** The `doge` binary (published to crates.io as `dogelang`).
Subcommands, caching, install hints. No language semantics here.

## Layout

- `main.rs`: each command's handler; `DOGE_INTERP` runs a script on `doge-interp`.
  `commands.rs`: the command and option table ([list](../../docs/CLI.md#commands)) read by
  `args.rs` (parser), `help.rs`, and doge-guards (by path, so it depends on nothing).
- `style.rs`: `--color`, `✓`/ASCII symbols, report styling, `emit` to stdout.
- `new.rs`: `doge new`/`init`. `check.rs`: `doge check`. `format.rs`: `doge fmt`, with `diff.rs`
  (unified diff); `walk.rs`: the `.doge` files that paths name. `atomic_write.rs`: replacing a file whole.
- `test/`: `doge test` on the interpreter (`mod`), its console report (`report`), JUnit XML
  (`junit`). `repl/`: `mod` (terminal or piped), `input` (lines to entries), `session`
  (`:` commands), `editor` (completion, history).
- `deps.rs`: finds the project above a script and applies the `doge.lock` policy (`--locked`,
  `doge update`); `lockfile.rs` reads and writes `doge.lock`; `git.rs` runs git (mirror, checkout).
- `build.rs`: the cargo build and `spawn`/`install_binary`; `script_crate.rs`: the generated
  `Cargo.toml` (runtime source and features) and the embedded `Cargo.lock`; `cargo_failure.rs`:
  a failed build as a doge bug or a setup error; `signal.rs`: exit codes of a signalled script;
  `rustflags.rs`: cargo's rustflags, remapping this machine's paths out of the binary.
- `cache.rs`: the cache root and key (`BuildInputs`, salted with `DOGE_RUNTIME_HASH`);
  `cache_gc.rs`: the daily sweep and `doge cache`; `file_lock.rs`: the OS lock on builds and fetches;
  `paths.rs`: shown script paths, failed-write reports.
- `fnv.rs` (FNV-1a), `runtime_hash.rs` (runtime source digest), `script_lock.rs` (the `Cargo.lock`
  to embed): shared with the crate-root `build.rs` via `#[path]`.
- `rust_version.rs`: refuses a `rustc` older than the crate's `rust-version`.
- `scratch.rs`: unit tests' temp dirs, removed on drop.
- `DOGE_TEST_PANIC`: debug-only test seam: `main` panics after installing the hook.

## Rules specific to this crate

- **Rust never leaks** (root rule 11): a rustc rejection or a generated-code panic is reported as
  a compiler bug (`docs/ERRORS.md`). `main` installs
  `doge_runtime::report_panics_as_bugs` before anything else.
- CLI behaviour changes update `docs/CLI.md` and the **writing-doge** skill in the same change (rule 3).
- Cache keys must stay honest: anything that changes generated output must change the salt, or stale
  binaries get served.
