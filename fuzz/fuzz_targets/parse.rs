//! Lexing and parsing never panic; every diagnostic points into the input, and a
//! parsed script dumps.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(source) = doge_fuzz::source(data) else {
        return;
    };
    match doge_compiler::parse(doge_fuzz::PATH, source) {
        Ok(script) => {
            doge_compiler::dump(&script);
        }
        Err(diag) => doge_fuzz::sane_diagnostic(&diag, source),
    }
});
