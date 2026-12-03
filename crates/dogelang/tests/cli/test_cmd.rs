use std::path::PathBuf;

use crate::common::{cli_fixtures_dir, doge, examples_dir};

#[test]
fn test_runs_a_file_and_ignores_non_test_functions() {
    let fixture = cli_fixtures_dir().join("tests_pass.doge");
    let output = doge()
        .arg("test")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert!(output.status.success(), "all tests pass, so exit 0");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("✓ test_addition") && stdout.contains("✓ test_greeting"),
        "should report each test as passing, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("greet") || stdout.contains("test_greeting"),
        "the `greet` helper is not a test and must not run, got:\n{stdout}"
    );
    assert!(
        stdout.contains("2 passed"),
        "should aggregate a pass count, got:\n{stdout}"
    );
}

#[test]
fn test_initializes_top_level_constants_before_running_tests() {
    let fixture = cli_fixtures_dir().join("tests_const.doge");
    let output = doge()
        .arg("test")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert!(
        output.status.success(),
        "the top-level `so` constant is initialized, so the test passes, got:\n{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("✓ test_uses_top_level_const"),
        "the const-using test should pass, got:\n{stdout}"
    );
}

#[test]
fn test_reports_a_failing_assertion_with_location() {
    let fixture = cli_fixtures_dir().join("tests_fail.doge");
    let output = doge()
        .arg("test")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert_eq!(output.status.code(), Some(1), "a failing test exits 1");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("✓ test_ok"),
        "the passing test still runs, got:\n{stdout}"
    );
    assert!(
        stdout.contains("✗ test_broken: AssertError: one is not two"),
        "should name the failing test and its message, got:\n{stdout}"
    );
    assert!(
        stdout.contains("tests_fail.doge:6"),
        "should carry the failing assertion's location, got:\n{stdout}"
    );
    assert!(
        stdout.contains("1 passed, 1 failed"),
        "should aggregate pass/fail counts, got:\n{stdout}"
    );
}

#[test]
fn a_failure_inside_an_imported_module_points_at_the_module() {
    let fixture = cli_fixtures_dir()
        .join("module_error_test")
        .join("test_module_error.doge");
    let output = doge()
        .arg("test")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert_eq!(output.status.code(), Some(1), "a failing test exits 1");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("✗ test_share_among_nobody: DivisionByZero: cannot // by zero ("),
        "should name the failing test and its error, got:\n{stdout}"
    );
    assert!(
        stdout.contains("crumbs.doge:2:12)"),
        "should point at the module line that raised, got:\n{stdout}"
    );
}

#[test]
fn test_discovers_test_files_recursively_in_a_directory() {
    let dir = cli_fixtures_dir().join("test_suite");
    let output = doge()
        .arg("test")
        .arg(&dir)
        .output()
        .expect("the doge binary should run");

    assert!(
        output.status.success(),
        "every discovered test passes, exit 0"
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("✓ test_a") && stdout.contains("✓ test_b") && stdout.contains("✓ test_c"),
        "should discover test_*.doge at any depth, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("test_should_be_ignored"),
        "helper.doge is not a test_*.doge file and must be skipped, got:\n{stdout}"
    );
    assert!(
        stdout.contains("3 passed"),
        "should aggregate across files, got:\n{stdout}"
    );
}

#[test]
fn test_resolves_a_projects_declared_dependency() {
    let workdir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/test-with-deps"));
    let _ = std::fs::remove_dir_all(&workdir);
    let greet = workdir.join("lib/greet");
    std::fs::create_dir_all(&greet).expect("scratch project dirs");

    std::fs::write(
        workdir.join("doge.toml"),
        "[package]\nname = \"app\"\n\n[dependencies]\ngreet = { path = \"lib/greet\" }\n",
    )
    .expect("write app manifest");
    std::fs::write(greet.join("doge.toml"), "[package]\nname = \"greet\"\n")
        .expect("write dep manifest");
    std::fs::write(
        greet.join("main.doge"),
        "such hello much who:\n    return \"hi \" + who\nwow\nwow\n",
    )
    .expect("write dep entry");
    std::fs::write(
        workdir.join("test_greet.doge"),
        "so greet\n\nsuch test_hello:\n    amaze greet.hello(\"x\") == \"hi x\"\nwow\nwow\n",
    )
    .expect("write the test file");

    let output = doge()
        .arg("test")
        .arg("test_greet.doge")
        .current_dir(&workdir)
        .output()
        .expect("the doge binary should run");

    assert!(
        output.status.success(),
        "a test importing a declared dependency should pass, stderr:\n{}\nstdout:\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout),
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("✓ test_hello") && stdout.contains("1 passed"),
        "should run the dependency-importing test, got:\n{stdout}"
    );
}

#[test]
fn test_with_no_test_functions_reports_an_empty_suite() {
    let hello = examples_dir().join("hello.doge");
    let output = doge()
        .arg("test")
        .arg(&hello)
        .output()
        .expect("the doge binary should run");

    assert_eq!(
        output.status.code(),
        Some(1),
        "an empty suite exits non-zero"
    );
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.contains("very empty. much untested."),
        "should be a doge-flavored empty-suite message, got:\n{stderr}"
    );
}
