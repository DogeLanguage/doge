mod common;

use std::path::PathBuf;

use common::{example_files, files_with_extension};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

#[test]
fn every_example_parses_and_checks() {
    for path in example_files() {
        let name = path.display().to_string();
        let source = std::fs::read_to_string(&path).expect("readable example");

        let program = match doge_compiler::load(&name, &source) {
            Ok(program) => program,
            Err(diag) => panic!("{name} should parse and load, but:\n{}", diag.render()),
        };
        if let Err(diag) = doge_compiler::check_program(&program) {
            panic!("{name} should check clean, but:\n{}", diag.render());
        }
    }
}

#[test]
fn every_fixture_fails_with_the_expected_diagnostic() {
    // Each `<name>.doge` fixture pairs with a `<name>.expected` substring its rendered
    // diagnostic must contain. Both are auto-discovered; an unpaired file on either
    // side fails instead of being skipped.
    let dir = fixtures_dir();
    let orphans: Vec<String> = files_with_extension(&dir, "expected")
        .iter()
        .filter(|expected| !expected.with_extension("doge").is_file())
        .map(|expected| expected.display().to_string())
        .collect();
    assert!(
        orphans.is_empty(),
        "every .expected file needs a sibling .doge fixture, orphaned: {}",
        orphans.join(", ")
    );

    let fixtures = files_with_extension(&dir, "doge");
    assert!(
        !fixtures.is_empty(),
        "no .doge fixtures found in {}",
        dir.display()
    );
    for path in fixtures {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();

        let expected_path = path.with_extension("expected");
        let expected = std::fs::read_to_string(&expected_path).unwrap_or_else(|_| {
            panic!("fixture {file} has no sibling {}", expected_path.display())
        });
        let expected = expected.trim();
        assert!(
            !expected.is_empty(),
            "{}: expected-diagnostic file is empty",
            expected_path.display()
        );

        let source = std::fs::read_to_string(&path).expect("readable fixture");

        // Loaded by its crate-relative path, so an import of `modules/…` resolves
        // and the rendered location in `.expected` is stable. A fixture fails at
        // the parse/load or the check stage.
        let rel = format!("tests/fixtures/{file}");
        let rendered = match doge_compiler::load(&rel, &source) {
            Err(diag) => diag.render(),
            Ok(program) => match doge_compiler::check_program(&program) {
                Err(diag) => diag.render(),
                Ok(()) => panic!("{file} should have failed, but loaded and checked clean"),
            },
        };

        assert!(
            rendered.contains(expected),
            "{file}: expected diagnostic to contain {expected:?}, got:\n{rendered}"
        );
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
        if doge_compiler::check_program(&program).is_ok() {
            let rust = doge_compiler::generate_program(&program);
            assert!(
                rust.contains("fn main()"),
                "{name}: generated Rust has no main"
            );
        }
    }
}
