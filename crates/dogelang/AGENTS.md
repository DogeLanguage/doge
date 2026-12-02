# dogelang

**The user's terminal experience.** The `doge` binary (published to crates.io as `dogelang`).
Subcommands, caching, install hints. No language semantics here.

## Layout

- hand-rolled args; `bark`/`build`/`check`/`fmt`/`lsp`/`repl` subcommands. `repl.rs` is the interactive
  loop; `lsp` calls `doge-lsp`; the `DOGE_INTERP` env runs a file through `doge-interp`.
- `cache.rs` — build cache, salted with crate version + codegen rev + a hash of `doge-runtime` source
  (from `build.rs`).
- `src/build.rs` — cargo build glue.
- `DOGE_TEST_PANIC` — test-only seam, honoured only in debug builds: `main` panics right after
  installing the panic hook so `tests/cli.rs` can assert the bug report.

## Rules specific to this crate

- **Rust never leaks** (root rule 11): no rustc output, Rust type names, or Rust panics reach the user.
  A rustc rejection or a panic from generated code is a compiler bug — report it as one
  (`very bug. much sorry.`, exact text in `docs/ERRORS.md`), never raw. `main` installs
  `doge_runtime::report_panics_as_bugs` before anything else.
- CLI behaviour changes update `docs/CLI.md` and the **writing-doge** skill in the same change (rule 3).
- Cache keys must stay honest: anything that changes generated output must change the salt, or stale
  binaries get served.
