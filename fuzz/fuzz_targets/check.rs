//! The checker never panics, and a program it finds no error in always generates
//! Rust: every compile error is the checker's, never a codegen panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(source) = doge_fuzz::source(data) else {
        return;
    };
    doge_fuzz::on_front_end_stack(|| {
        let Ok(script) = doge_compiler::parse(doge_fuzz::PATH, source) else {
            return;
        };
        let program = match doge_compiler::single_file_program(doge_fuzz::PATH, source, script) {
            Ok(program) => program,
            Err(diags) => return doge_fuzz::sane_diagnostics(&diags, source),
        };
        let diags = doge_compiler::check_program(&program);
        for diag in &diags {
            doge_fuzz::sane_diagnostic(diag, source);
        }
        if !diags.has_errors() {
            let rust = doge_compiler::generate_program(&program);
            assert!(rust.contains("fn main()"), "generated Rust has no main");
        }
    });
});
