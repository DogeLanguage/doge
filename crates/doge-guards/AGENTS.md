# doge-guards

**Keeping the repo's rules mechanically honest.** Guard tests that read the repo as text (sources,
manifests, workflows) and fail with the exact fix. No language behaviour here; never published.

## Layout

- `src/repo.rs`: `repo_root`, `read` (CRLF-normalised), `rel` (`/`-separated), `rs_files`,
  `crate_dirs`, `doc_files`.
- `src/rust_src.rs`: lexical Rust view: code vs comments/literals, production vs `#[cfg(test)]` code,
  plain `//` blocks, panicking calls with their message, `enum_variants`.
- `src/md.rs`: just enough Markdown: sections, table rows, backticked tokens, links, anchors.
- `src/toml_lite.rs` / `src/yaml_lite.rs`: just enough `Cargo.toml` and GitHub-workflow parsing.
- `src/ratchet.rs`: allowlists and counters that only shrink.
- `src/contract.rs`: list comparison and failure reporting shared by the contract tests.
- `tests/architecture.rs`: file sizes, comment blocks, crate dependency matrix, check/codegen
  isolation, panic messages, em dashes in messages, codegen diagnostics and emitted control
  flow, dependency reasons.
- `tests/workspace.rs`: version/MSRV invariants, release publish set and order, the CI package
  job running `scripts/package-dry-run.sh`, the CI aggregate job, CI ↔ `scripts/verify.sh` parity,
  the jscpd limits only going down.
- `tests/docs_contract.rs`: docs and editor files against the code: stdlib modules, builtins,
  methods, keywords, CLI subcommands, value types, error kinds, dependencies, arity wording.
- `tests/docs_hygiene.rs`: crate layouts, paths and links, lists outside their owner doc, history
  phrasing (docs and Rust comments), examples that run as tests, the docs index copy, bug-report URLs.
- `tests/natives.rs`: the runtime `natives` registry against `BUILTINS`/`MODULES`: every function
  and constant resolves, every wrapper takes exactly its table's arity range.
- `tests/messages.rs`: runtime error messages over a sample grid against `snapshots/messages/`;
  bless with `DOGE_BLESS=1 cargo test -p doge-guards --test messages`. Linux only, in a temp dir.
- `tests/agents_contract.rs`: skill mirrors, tool adapters, doc size caps, prose line length, a
  crate-map row and `AGENTS.md` per crate.

## Rules specific to this crate

- **Allowlists only shrink.** Fix the offender; never add an entry or raise a ceiling, limit, or counter
  without the owner's approval. A stale entry fails too: remove or lower it.
- **Failure messages name the fix** and the file that owns it; ratchets print the full regenerated
  constant so re-seeding is a paste.
- Allowlists are sorted, one entry per line, keyed by path (and message), never by line number.
- Std only, no dependencies; file reading, deterministic (sort everything), Windows-safe (strip
  `\r`, `Path::join`, compare `/`-normalised paths, no shelling out).
