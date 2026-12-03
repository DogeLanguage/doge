use std::path::PathBuf;

use crate::common::{cli_fixtures_dir, doge, doge_cached};

#[test]
fn an_unknown_command_prints_usage_and_exits_two() {
    // A bare `doge` starts the REPL, so only an unrecognized subcommand gets usage.
    let output = doge()
        .arg("frobnicate")
        .arg("x.doge")
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(2), "expected exit 2");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.starts_with("very usage. much confuse.") && stderr.contains("usage: doge"),
        "should print usage, got:\n{stderr}"
    );
}

#[test]
fn runtime_error_reports_path_line_and_source() {
    let fixture = cli_fixtures_dir().join("divide_by_zero.doge");
    let source_line = std::fs::read_to_string(&fixture)
        .expect("divide_by_zero.doge")
        .lines()
        .nth(2)
        .expect("line 3")
        .to_string();

    let output = doge_cached()
        .arg("bark")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert_eq!(output.status.code(), Some(1), "a runtime error exits 1");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.contains("very error. much broken."),
        "should be doge-flavored, got:\n{stderr}"
    );
    assert!(
        stderr.contains("divide_by_zero.doge:3"),
        "should carry the script path and line, got:\n{stderr}"
    );
    assert!(
        stderr.contains("by zero"),
        "should explain the division error, got:\n{stderr}"
    );
    assert!(
        stderr.contains(&source_line),
        "should embed the offending line-3 source ({source_line:?}), got:\n{stderr}"
    );
}

#[test]
fn both_engines_show_the_same_source_line_for_carriage_return_endings() {
    let dir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/carriage-return"));
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    let script = dir.join("cr.doge");
    std::fs::write(&script, "such x = 0\r\nbark 1 / x\r\nwow\r").expect("write the script");

    let compiled = doge_cached()
        .arg("bark")
        .arg(&script)
        .output()
        .expect("the doge binary should run");
    let interpreted = doge()
        .env("DOGE_INTERP", "1")
        .arg("bark")
        .arg(&script)
        .output()
        .expect("the doge binary should run");

    let compiled = String::from_utf8(compiled.stderr).expect("utf-8 stderr");
    let interpreted = String::from_utf8(interpreted.stderr).expect("utf-8 stderr");
    assert!(
        compiled.contains("cr.doge:2:6\n  2 | bark 1 / x\n    |      ^^^^^ cannot / by zero\n"),
        "should point at line 2 without its carriage return, got:\n{compiled:?}"
    );
    assert_eq!(compiled, interpreted, "both engines render the same report");
}

#[test]
fn caught_error_exposes_type_file_and_line() {
    let fixture = cli_fixtures_dir().join("caught_error_fields.doge");
    let output = doge_cached()
        .arg("bark")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert!(
        output.status.success(),
        "a caught error runs cleanly, exit={:?}",
        output.status.code()
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("IndexOutOfBounds"),
        "err.type names the category, got:\n{stdout}"
    );
    assert!(
        stdout.contains("caught_error_fields.doge"),
        "err.file carries the script path, got:\n{stdout}"
    );
    assert!(
        stdout.lines().any(|line| line == "3"),
        "err.line is the raise line (3), got:\n{stdout}"
    );
}

#[test]
fn uncaught_bonk_reports_path_and_line() {
    let fixture = cli_fixtures_dir().join("bonk.doge");
    let output = doge_cached()
        .arg("bark")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert_eq!(output.status.code(), Some(1), "an uncaught bonk exits 1");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert_eq!(stdout, "before\n", "the bark before the bonk still runs");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.contains("very error. much broken."),
        "should be doge-flavored, got:\n{stderr}"
    );
    assert!(
        stderr.contains("bonk.doge:2"),
        "should carry the script path and line, got:\n{stderr}"
    );
    assert!(
        stderr.contains("such bad"),
        "should show the bonked message, got:\n{stderr}"
    );
}

#[test]
fn uncaught_amaze_reports_path_line_and_message() {
    let fixture = cli_fixtures_dir().join("amaze_fail.doge");
    let output = doge_cached()
        .arg("bark")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert_eq!(output.status.code(), Some(1), "a failed amaze exits 1");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert_eq!(stdout, "before\n", "the bark before the amaze still runs");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.contains("very error. much broken."),
        "should be doge-flavored, got:\n{stderr}"
    );
    assert!(
        stderr.contains("amaze_fail.doge:3"),
        "should carry the script path and line, got:\n{stderr}"
    );
    assert!(
        stderr.contains("age much wrong"),
        "should show the amaze message, got:\n{stderr}"
    );
}

#[test]
fn recursion_limit_is_a_catchable_doge_error() {
    let fixture = cli_fixtures_dir().join("deep_recursion.doge");
    let output = doge_cached()
        .arg("bark")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert_eq!(output.status.code(), Some(1), "runaway recursion exits 1");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.contains("very error. much broken."),
        "should be doge-flavored, got:\n{stderr}"
    );
    assert!(
        stderr.contains("too much recursion"),
        "should explain the recursion limit, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("stack overflow") && !stderr.contains("panicked"),
        "no Rust abort should leak, got:\n{stderr}"
    );
}

#[cfg(debug_assertions)]
#[test]
fn a_panic_is_reported_as_a_doge_bug_never_raw_rust() {
    let output = doge()
        .env("DOGE_TEST_PANIC", "1")
        .output()
        .expect("the doge binary should run");

    assert_eq!(output.status.code(), Some(101), "a panic exits 101");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(
        stderr.starts_with("very bug. much sorry.\n"),
        "should be the doge bug report, got:\n{stderr}"
    );
    assert!(
        stderr.contains("this is a doge bug, not your script")
            && stderr.contains("https://github.com/DogeLanguage/doge/issues")
            && stderr.contains("forced by DOGE_TEST_PANIC"),
        "should blame doge, link the issues, and carry the log, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("thread '") && !stderr.contains("panicked at"),
        "no raw Rust panic should leak, got:\n{stderr}"
    );
}

#[test]
fn color_always_and_never_reach_a_runtime_error_from_either_engine() {
    let fixture = cli_fixtures_dir().join("divide_by_zero.doge");
    for interpreted in [false, true] {
        let run = |choice: &str, var: &str| {
            let mut command = doge_cached();
            if interpreted {
                command.env("DOGE_INTERP", "1");
            }
            let output = command
                .args(["--color", choice, "bark"])
                .arg(&fixture)
                .env(var, "1")
                .env("CLICOLOR", "0")
                .env("TERM", "dumb")
                .output()
                .expect("the doge binary should run");
            String::from_utf8(output.stderr).expect("utf-8 stderr")
        };
        let always = run("always", "NO_COLOR");
        assert!(
            always.contains("\x1b[1;31mvery error. much broken."),
            "always wins over NO_COLOR, CLICOLOR=0, and TERM=dumb (interpreted: {interpreted}), got:\n{always:?}"
        );
        let never = run("never", "CLICOLOR_FORCE");
        assert!(
            never.contains("very error. much broken.") && !never.contains('\x1b'),
            "never wins over CLICOLOR_FORCE (interpreted: {interpreted}), got:\n{never:?}"
        );
    }
}
