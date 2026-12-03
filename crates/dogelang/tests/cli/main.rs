//! End-to-end tests for the `doge` binary: they spawn the real compiled
//! executable (via `CARGO_BIN_EXE_doge`) the way a user would.

mod bark;
mod build;
mod check;
mod common;
mod diagnostics;
mod errors;
mod fmt;
mod lsp;
mod modules;
mod new;
mod repl;
mod script_lock;
mod test_cmd;
#[cfg(unix)]
mod toolchain;
