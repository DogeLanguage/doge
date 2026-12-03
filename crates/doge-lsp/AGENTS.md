# doge-lsp

**The language server behind `doge lsp`.** Thin glue over `doge-compiler` — no language logic of its own.

## Layout

- `lib.rs`: the protocol loop and the open-buffer map.
- `convert.rs`: `Diagnostic`/`Completion` → `lsp-types` (UTF-16 positions), analysed on a big stack.

## Rules specific to this crate

- **Reuse, don't reimplement:** diagnostics reuse `load` + `check_program` (identical to `doge check`);
  completion reuses `doge_compiler::complete`. If you need new analysis, add it in `doge-compiler` and
  call it here.
- Its dependencies (`lsp-server`, `lsp-types`, `serde_json`) are listed with their reasons in
  [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md#dependencies); a further dep still needs a stated
  reason (root rule 10).
