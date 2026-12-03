use crate::common::{doge, examples_dir, fixtures_dir};

#[test]
fn check_on_a_good_program_prints_nothing() {
    let hello = examples_dir().join("hello.doge");
    let output = doge()
        .arg("check")
        .arg(&hello)
        .output()
        .expect("the doge binary should run");

    assert!(output.status.success(), "expected exit 0");
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
}

#[test]
fn check_ast_dumps_the_syntax_tree_of_a_clean_script_only() {
    let hello = examples_dir().join("hello.doge");
    let output = doge()
        .args(["check", "--ast"])
        .arg(&hello)
        .output()
        .expect("the doge binary should run");
    assert!(output.status.success(), "expected exit 0");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(stdout.starts_with("Script"), "got:\n{stdout}");

    let bad = doge()
        .args(["check", "--ast"])
        .arg(fixtures_dir().join("missing_wow.doge"))
        .output()
        .expect("the doge binary should run");
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty(), "no tree for a script with an error");
}

#[test]
fn check_names_a_directory_or_a_missing_file_precisely() {
    let output = doge()
        .arg("check")
        .arg(examples_dir())
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("very folder. much confuse."), "{stderr}");
    assert!(stderr.contains("is a directory, not a script"), "{stderr}");

    let output = doge()
        .args(["check", "no_such_script.doge"])
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("very missing. much file."), "{stderr}");
    assert!(!stderr.contains("os error"), "{stderr}");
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
