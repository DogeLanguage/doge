//! Argument parsing: help, version, `--`, option forms, usage errors, colour.

use std::path::PathBuf;
use std::process::Output;

use crate::common::{cli_fixtures_dir, doge, examples_dir, fixtures_dir};

fn run(args: &[&str]) -> Output {
    doge()
        .args(args)
        .output()
        .expect("the doge binary should run")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("utf-8 output")
}

#[test]
fn help_goes_to_stdout_and_exits_zero_on_doge_and_every_command() {
    for args in [&["--help"][..], &["-h"], &["help"]] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        let stdout = text(&output.stdout);
        assert!(
            stdout.contains("Usage: doge [options] <command>"),
            "{stdout}"
        );
        assert!(stdout.contains("  bark "), "{stdout}");
        assert!(output.stderr.is_empty(), "{args:?}");
    }
    for command in [
        "new", "init", "bark", "build", "check", "fmt", "test", "update", "cache", "explain",
        "lsp", "repl", "help",
    ] {
        for args in [
            vec![command, "--help"],
            vec![command, "-h"],
            vec!["help", command],
        ] {
            let output = run(&args);
            assert_eq!(output.status.code(), Some(0), "{args:?}");
            let stdout = text(&output.stdout);
            assert!(
                stdout.starts_with(&format!("doge {command}: ")),
                "{args:?}: {stdout}"
            );
            assert!(
                stdout.contains(&format!("Usage: doge {command} [options]")),
                "{stdout}"
            );
        }
    }
}

#[test]
fn new_help_creates_nothing() {
    let dir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/usage-new-help"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    let output = doge()
        .args(["new", "--help"])
        .current_dir(&dir)
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(0));
    let left = std::fs::read_dir(&dir).expect("list").count();
    assert_eq!(left, 0, "doge new --help must not create a directory");
}

#[test]
fn version_prints_the_doge_version() {
    for flag in ["--version", "-V"] {
        let output = run(&[flag]);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(
            text(&output.stdout),
            format!("doge {}\n", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn usage_errors_exit_two_on_stderr_with_a_suggestion() {
    let hello = examples_dir().join("hello.doge");
    let hello = hello.to_str().expect("utf-8 path");
    for (args, expected) in [
        (vec!["barc"], "did you mean doge bark?"),
        (vec!["hello.doge"], "run a script with doge bark hello.doge"),
        (
            vec!["check", "--fomat", "json", hello],
            "did you mean --format?",
        ),
        (
            vec!["check", "--format", "xml", hello],
            "--format takes text or json, not xml",
        ),
        (vec!["build", "-o"], "-o/--output needs a value"),
        (vec!["new"], "doge new needs <name>"),
        (vec!["cache", "clen"], "did you mean doge cache clean?"),
        (vec!["fmt", "--check", "--check"], "--check is given twice"),
        (vec!["repl", "extra"], "doge repl takes no arguments"),
        (vec!["--colour", "never"], "did you mean --color?"),
        (
            vec!["--color", "alwys"],
            "--color takes auto, always or never, not alwys",
        ),
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let stderr = text(&output.stderr);
        assert!(
            stderr.starts_with("very usage. much confuse.\n"),
            "{args:?}: {stderr}"
        );
        assert!(stderr.contains("usage: doge"), "{args:?}: {stderr}");
        assert!(stderr.contains(expected), "{args:?}: {stderr}");
    }
}

#[test]
fn both_option_forms_and_any_order_work() {
    let bad = fixtures_dir().join("undeclared_name.doge");
    for args in [
        vec!["check", "--format", "json"],
        vec!["check", "--format=json"],
    ] {
        let output = doge()
            .args(&args)
            .arg(&bad)
            .output()
            .expect("the doge binary should run");
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(text(&output.stdout).starts_with("{\"code\":"), "{args:?}");
    }
    let output = doge()
        .arg("check")
        .arg(&bad)
        .arg("--format=json")
        .output()
        .expect("the doge binary should run");
    assert!(
        text(&output.stdout).starts_with("{\"code\":"),
        "options after the path"
    );
}

#[test]
fn double_dash_ends_options_and_reaches_the_script() {
    let script = cli_fixtures_dir().join("args_echo.doge");
    let output = doge()
        .env("DOGE_INTERP", "1")
        .arg("bark")
        .arg(&script)
        .args(["--", "--flag", "-x"])
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("--flag") && stdout.contains("-x"),
        "{stdout}"
    );
    assert_eq!(stdout, "--flag\n-x\n", "the separator is dropped");
}

#[test]
fn color_always_and_never_override_the_environment() {
    let bad = fixtures_dir().join("undeclared_name.doge");
    let output = doge()
        .args(["--color", "always", "check"])
        .arg(&bad)
        .env("NO_COLOR", "1")
        .output()
        .expect("the doge binary should run");
    assert!(
        text(&output.stderr).contains("\x1b[1;31m"),
        "always wins over NO_COLOR"
    );
    let output = doge()
        .args(["check", "--color=never"])
        .arg(&bad)
        .env("CLICOLOR_FORCE", "1")
        .output()
        .expect("the doge binary should run");
    assert!(
        !text(&output.stderr).contains('\x1b'),
        "never wins over CLICOLOR_FORCE"
    );
    let output = doge()
        .arg("check")
        .arg(&bad)
        .env("CLICOLOR_FORCE", "1")
        .env_remove("NO_COLOR")
        .output()
        .expect("the doge binary should run");
    assert!(
        text(&output.stderr).contains('\x1b'),
        "auto honours CLICOLOR_FORCE"
    );
}

#[test]
fn a_missing_action_lists_the_actions_and_update_outside_a_project_says_cd() {
    let output = run(&["cache"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output.stderr).contains("doge cache needs <action>: clean or dir"),
        "{}",
        text(&output.stderr)
    );
    let outside = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-project");
    std::fs::create_dir_all(&outside).expect("create the dir");
    let output = doge()
        .arg("update")
        .current_dir(&outside)
        .output()
        .expect("the doge binary should run");
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.starts_with("very project. much missing."),
        "{stderr}"
    );
    assert!(
        stderr.trim_end().ends_with(
            "such fix: cd into the project whose doge.lock to update, then run doge update again"
        ),
        "{stderr}"
    );
}
