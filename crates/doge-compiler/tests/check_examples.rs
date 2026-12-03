mod common;

use common::example_files;

#[test]
fn every_example_parses_and_checks() {
    for path in example_files() {
        let name = path.display().to_string();
        let source = std::fs::read_to_string(&path).expect("readable example");

        let program = match doge_compiler::load(&name, &source) {
            Ok(program) => program,
            Err(diag) => panic!("{name} should parse and load, but:\n{}", diag.render()),
        };
        let diags = doge_compiler::check_program(&program);
        if !diags.is_empty() {
            panic!("{name} should check clean, but:\n{}", diags.render());
        }
    }
}

#[test]
fn check_ok_implies_codegen_ok() {
    // Codegen raises no user diagnostics: every compile error is the checker's, so
    // a program that checks clean must generate without a compiler-bug panic.
    for path in example_files() {
        let name = path.display().to_string();
        let source = std::fs::read_to_string(&path).expect("readable example");
        let program = doge_compiler::load(&name, &source).expect("example loads");
        if !doge_compiler::check_program(&program).has_errors() {
            let rust = doge_compiler::generate_program(&program);
            assert!(
                rust.contains("fn main()"),
                "{name}: generated Rust has no main"
            );
        }
    }
}
