//! Lexing and parsing never panic; every diagnostic points into the input, and a
//! parsed script dumps.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(source) = doge_fuzz::source(data) else {
        return;
    };
    doge_fuzz::on_front_end_stack(|| match doge_compiler::parse(doge_fuzz::PATH, source) {
        Ok(script) => {
            doge_compiler::dump(&script);
        }
        Err(diags) => doge_fuzz::sane_diagnostics(&diags, source),
    });
});
