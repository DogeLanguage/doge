# doge-lsp

**The language server behind `doge lsp`.** Protocol glue over `doge-compiler`; no language logic.

## Layout

- `lib.rs`: handshake, capabilities, `Dependencies`. `server.rs`: the message loop. `guard.rs`:
  big stack, panics caught. `analysis.rs`: programs, diagnostics. `deps.rs`: background fetches.
  `features.rs`: requests. `convert.rs`: positions, quick fixes. `tests/`: `protocol`, `diagnostics`,
  `features`, `actions`.

## Rules specific to this crate

- New analysis goes in `doge-compiler`; call it here.
- Its dependencies and their reasons are in [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md#dependencies);
  a new one needs a stated reason (root rule 10).
