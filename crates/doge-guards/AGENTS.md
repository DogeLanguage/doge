# doge-guards

**Keeping the repo's rules mechanically honest.** Guard tests that read the repo as text and fail
with the exact fix. No language behaviour here; never published.

## Layout

- `src/repo.rs`: `repo_root`, `read` (CRLF-normalised), `rel`, `rs_files`, `crate_dirs`,
  `doc_files`, `workflow_files`.
- `src/rust_src.rs`: lexical Rust view: code vs comments/literals, production vs `#[cfg(test)]` code,
  plain `//` blocks, panicking calls with their message, `enum_variants`.
- `src/md.rs`, `src/toml_lite.rs`, `src/yaml_lite.rs`: just enough Markdown, TOML and workflow YAML.
- `src/ratchet.rs`: allowlists and counters that only shrink.
- `src/contract.rs`: list comparison and failure reports.
- `src/cli.rs`: the `doge` command table (dogelang `commands.rs`, by path).
- `tests/architecture.rs`: file sizes, comment blocks, dependency matrix, check/codegen isolation,
  panic messages, the runtime's no-panic lints, em dashes, codegen diagnostics and control flow,
  dependency reasons.
- `tests/workspace.rs`: version/MSRV invariants, CI package and aggregate jobs, CI ↔ `verify.sh`
  parity, jscpd pin and limits, `CHANGELOG.md`, panic=unwind.
- `tests/workflows.rs`: workflow hardening, toolchain and cargo-fuzz pins, release publish plan.
- `tests/docs_contract.rs`: docs and editor files against the code: stdlib modules, builtins,
  methods, keywords, grammar, CLI commands/options, value types, error kinds, dependencies, arity wording.
- `tests/docs_hygiene.rs`: crate layouts, paths and links, lists outside their owner doc, history
  phrasing, examples that run and cover the language, the docs index, bug-report URLs.
- `tests/hover_docs.rs`: `stdlib_docs.tsv` (hover text) from STDLIB.md.
- `tests/natives.rs`: runtime `natives` and run-time binding against `BUILTINS`/`MODULES` and
  `bind_plan`.
- `tests/messages.rs`: runtime messages over a sample grid vs `snapshots/messages/` (Linux only).
- `tests/doc_examples.rs`: each ```doge block in docs and skills checks, unless fenced
  ```doge fragment.
- `tests/agents_contract.rs`: skill mirrors, tool adapters, doc size caps, prose line length, a
  crate-map row and `AGENTS.md` per crate.

## Rules specific to this crate

- **Allowlists only shrink.** Fix the offender; never add an entry or raise a ceiling, limit, or counter
  without the owner's approval. A stale entry fails too: remove or lower it.
- **Failure messages name the fix** and the file that owns it; ratchets print the regenerated
  constant so re-seeding is a paste.
- Allowlists are sorted, one entry per line, keyed by path (and message), never by line number.
- Std only, no dependencies; file reading, deterministic (sort everything), Windows-safe (strip
  `\r`, `Path::join`, compare `/`-normalised paths, no shelling out).
