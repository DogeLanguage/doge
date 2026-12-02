use crate::common::{doge, examples_dir, fixtures_dir};

#[test]
fn check_on_a_good_program_dumps_the_ast() {
    let hello = examples_dir().join("hello.doge");
    let output = doge()
        .arg("check")
        .arg(&hello)
        .output()
        .expect("the doge binary should run");

    assert!(output.status.success(), "expected exit 0");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.starts_with("Script"),
        "dump should start with Script, got:\n{stdout}"
    );
}

#[test]
fn check_on_a_bad_program_prints_a_diagnostic_to_stderr() {
    let bad = fixtures_dir().join("missing_wow.doge");
    let output = doge()
        .arg("check")
        .arg(&bad)
        .output()
        .expect("the doge binary should run");

    assert_eq!(output.status.code(), Some(1), "expected exit 1");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.contains("very"),
        "diagnostic should be doge-flavored, got:\n{stderr}"
    );
    assert!(output.stdout.is_empty(), "no AST dump on failure");
}

#[test]
fn check_reports_the_call_errors_a_build_would() {
    // Arity and keyword errors once surfaced only when building; `doge check`
    // reports them too, across files as well as within one.
    for (fixture, message) in [
        ("arity_function.doge", "add takes 2 arguments, got 1"),
        (
            "arity_user_module.doge",
            "utils.square takes 1 argument, got 3",
        ),
        (
            "kwargs_method.doge",
            "keyword arguments only work when doge knows the function at compile time",
        ),
    ] {
        let output = doge()
            .arg("check")
            .arg(fixtures_dir().join(fixture))
            .output()
            .expect("the doge binary should run");

        assert_eq!(output.status.code(), Some(1), "{fixture}: expected exit 1");
        let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
        assert!(
            stderr.contains(message),
            "{fixture}: expected {message:?}, got:\n{stderr}"
        );
        assert!(
            output.stdout.is_empty(),
            "{fixture}: no AST dump on failure"
        );
    }
}
