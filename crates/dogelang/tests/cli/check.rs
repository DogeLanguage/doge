use std::path::PathBuf;
use std::process::Output;

use crate::common::{doge, examples_dir, fixtures_dir, native};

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
fn check_names_a_missing_file_precisely() {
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
        ("kwargs_super.doge", "Shibe.init has no parameter nam"),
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

/// A scratch directory holding `files`.
fn scratch_dir(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/check-dirs")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    for (file, contents) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("scratch dirs");
        std::fs::write(path, contents).expect("seed a file");
    }
    dir
}

fn check_in(dir: &PathBuf, args: &[&str]) -> (Option<i32>, String, String) {
    let output: Output = doge()
        .arg("check")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("the doge binary should run");
    (
        output.status.code(),
        String::from_utf8(output.stdout).expect("utf-8 stdout"),
        String::from_utf8(output.stderr).expect("utf-8 stderr"),
    )
}

const UNUSED_LOCAL: &str = "such f:\n    such unused = 1\n    return 2\nwow\nbark f()\nwow\n";
const UNDECLARED: &str = "bark nope\nwow\n";
const HELPER: &str = "such help:\n    such idle = 1\n    return 3\nwow\nwow\n";

fn mixed_tree(name: &str) -> PathBuf {
    scratch_dir(
        name,
        &[
            ("a/good.doge", "bark 1\nwow\n"),
            ("a/warn.doge", UNUSED_LOCAL),
            ("b/bad.doge", UNDECLARED),
            ("b/main.doge", "so helper\nbark helper.help()\nwow\n"),
            ("b/helper.doge", HELPER),
            (".hidden/skipped.doge", UNDECLARED),
            ("target/skipped.doge", UNDECLARED),
            ("notes.txt", "not doge"),
        ],
    )
}

/// Issue #86: paths and directories are found as `doge fmt` finds them, every
/// file is checked, and each diagnostic prints once, even from a module that a
/// checked script imports and that is checked itself.
#[test]
fn check_takes_many_paths_and_reports_every_file_once() {
    let dir = mixed_tree("many");
    let (code, stdout, stderr) = check_in(&dir, &["a", "b"]);
    assert_eq!(
        code,
        Some(1),
        "an error in b/bad.doge fails the run: {stderr}"
    );
    assert!(stdout.is_empty(), "{stdout}");
    assert!(stderr.contains(&native("a/warn.doge:2:10")), "{stderr}");
    assert!(stderr.contains(&native("b/bad.doge:1:6")), "{stderr}");
    assert_eq!(
        stderr.matches(&native("b/helper.doge:2:10")).count(),
        1,
        "{stderr}"
    );
    assert!(!stderr.contains("skipped"), "{stderr}");
    assert!(
        stderr.contains("unused is never used\n\nsuch fix: use it, or name it _unused to show it is unused\n  2 |     such _unused = 1\n    |          ~~~~~~~\n\nvery"),
        "one blank line between reports: {stderr}"
    );

    let (code, _, stderr) = check_in(&dir, &["a"]);
    assert_eq!(code, Some(0), "warnings alone pass: {stderr}");
    let (code, _, stderr) = check_in(&dir, &["--deny-warnings", "a/good.doge", "a"]);
    assert_eq!(
        code,
        Some(1),
        "a warning fails under --deny-warnings: {stderr}"
    );
    assert_eq!(stderr.matches("(warning W0302)").count(), 1, "{stderr}");
    let (code, _, stderr) = check_in(&dir, &["a/good.doge", "b/helper.doge"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr.matches("(warning W0302)").count(), 1, "{stderr}");
}

#[test]
fn check_json_covers_every_file() {
    let dir = mixed_tree("json");
    let (code, stdout, stderr) = check_in(&dir, &["--format", "json", "."]);
    assert_eq!(code, Some(1));
    assert!(stderr.is_empty(), "{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{stdout}");
    for file in ["a/warn.doge", "b/bad.doge", "b/helper.doge"] {
        let line = format!("\"file\":\"{}\"", native(file).replace('\\', "\\\\"));
        assert_eq!(
            lines.iter().filter(|l| l.contains(&line)).count(),
            1,
            "{stdout}"
        );
    }
}

#[test]
fn check_warns_about_an_empty_directory_and_refuses_odd_operands() {
    let dir = mixed_tree("operands");
    std::fs::create_dir_all(dir.join("empty")).expect("an empty directory");
    let (code, _, stderr) = check_in(&dir, &["empty", "a/good.doge"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stderr.starts_with(
            "very folder. much empty. (warning)\n\n  doge found no .doge files in empty\n"
        ),
        "{stderr}"
    );

    let (code, _, stderr) = check_in(&dir, &["-", "a/good.doge"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("- checks stdin, so it takes no other paths"),
        "{stderr}"
    );
    let (code, _, stderr) = check_in(&dir, &["--ast", "a"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("--ast prints the syntax tree of one script"),
        "{stderr}"
    );
    let (code, stdout, _) = check_in(&dir, &["--ast", "a/good.doge"]);
    assert_eq!(code, Some(0));
    assert!(!stdout.is_empty(), "one script's tree");
}
