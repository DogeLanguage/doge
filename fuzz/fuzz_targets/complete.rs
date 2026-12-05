//! The lexer through its public entry for arbitrary buffers: completion, which
//! the language server runs on every mid-edit keystroke and which falls back to
//! a bare token scan when the buffer does not parse.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(source) = doge_fuzz::source(data) else {
        return;
    };
    let lines = doge_compiler::split_source_lines(source);
    let last = lines.last().map_or(0, |line| line.chars().count());
    let line = lines.len().max(1) as u32;
    doge_fuzz::on_front_end_stack(|| {
        doge_compiler::complete(doge_fuzz::PATH, source, line, last as u32 + 1);
        doge_compiler::complete(doge_fuzz::PATH, source, 1, 1);
        doge_compiler::complete(doge_fuzz::PATH, source, line + 1, 1);
    });
});
