use std::path::PathBuf;
use std::process::Output;

use crate::common::{doge, fixtures_dir};

fn scratch(name: &str, source: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, source).expect("write a scratch script");
    path
}

fn run(args: &[&str], path: &PathBuf, env: &[(&str, &str)]) -> Output {
    let mut cmd = doge();
    cmd.args(args)
        .arg(path)
        .env_remove("NO_COLOR")
        .env_remove("CLICOLOR_FORCE");
    for (key, value) in env {
        cmd.env(key, value);
    }
    cmd.output().expect("the doge binary should run")
}

#[test]
fn check_format_json_prints_one_object_per_diagnostic_on_stdout() {
    let fixture = fixtures_dir().join("duplicate_function.doge");
    let output = run(&["check", "--format", "json"], &fixture, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty(), "nothing on stderr in JSON mode");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1, "one line per diagnostic, got:\n{stdout}");
    let object = lines[0];
    for part in [
        "{\"code\":\"E0302\",\"severity\":\"error\",\"headline\":\"very twice. much name.\"",
        "\"message\":\"greet is already defined\"",
        "\"hint\":\"pick a different name\"",
        "\"range\":{\"start\":{\"line\":5,\"column\":1,\"offset\":30},\"end\":{\"line\":5,\"column\":11,\"offset\":40}}",
        "\"labels\":[{\"message\":\"first defined here\",\"range\":{\"start\":{\"line\":1,\"column\":1,\"offset\":0}",
    ] {
        assert!(object.contains(part), "missing {part} in {object}");
    }
}

#[test]
fn check_format_json_is_silent_on_a_clean_script_and_strict_about_its_value() {
    let clean = scratch("json_clean.doge", "bark 1\nwow\n");
    let output = run(&["check", "--format=json"], &clean, &[]);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty() && output.stderr.is_empty());

    let output = run(&["check", "--format", "xml"], &clean, &[]);
    assert_eq!(
        output.status.code(),
        Some(2),
        "an unknown format is a usage error"
    );
}

#[test]
fn check_format_composes_with_locked_in_any_order() {
    let bad = fixtures_dir().join("undeclared_name.doge");
    for args in [
        &["check", "--locked", "--format", "json"][..],
        &["check", "--format=json", "--locked"][..],
    ] {
        let output = run(args, &bad, &[]);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stderr.is_empty(), "{args:?}");
        let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
        assert!(
            stdout.starts_with("{\"code\":\"E0301\""),
            "{args:?}: {stdout}"
        );
    }
    let output = run(&["check", "--locked=yes"], &bad, &[]);
    assert_eq!(output.status.code(), Some(2), "--locked takes no value");
}

#[test]
fn explain_prints_the_index_entry_or_names_an_unknown_code() {
    let output = doge()
        .args(["explain", "E0212"])
        .output()
        .expect("doge runs");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(stdout.starts_with("E0212: nested too deeply\n\nHeadline: `very deep. much nest.`"));

    let output = doge()
        .args(["explain", "DivisionByZero"])
        .output()
        .expect("doge runs");
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("DivisionByZero\n"));

    let output = doge()
        .args(["explain", "E0000"])
        .output()
        .expect("doge runs");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(stderr
        .starts_with("very code. much unknown.\n\n  doge has no error code or kind named E0000"));
}

#[test]
fn diagnostics_are_coloured_only_when_asked_and_never_with_no_color() {
    let bad = fixtures_dir().join("undeclared_name.doge");
    let escape = |output: &Output| output.stderr.contains(&0x1b);
    assert!(
        !escape(&run(&["check"], &bad, &[])),
        "a pipe gets plain text"
    );
    let forced = run(&["check"], &bad, &[("CLICOLOR_FORCE", "1")]);
    assert!(escape(&forced), "CLICOLOR_FORCE colours a pipe");
    let both = run(
        &["check"],
        &bad,
        &[("CLICOLOR_FORCE", "1"), ("NO_COLOR", "1")],
    );
    assert!(!escape(&both), "NO_COLOR wins");
    let dumb = run(
        &["check"],
        &bad,
        &[("CLICOLOR_FORCE", "1"), ("CLICOLOR", "0"), ("TERM", "dumb")],
    );
    assert!(
        escape(&dumb),
        "CLICOLOR_FORCE wins over CLICOLOR=0 and TERM=dumb"
    );
    let always = run(
        &["--color", "always", "check"],
        &bad,
        &[("CLICOLOR", "0"), ("TERM", "dumb")],
    );
    assert!(escape(&always), "--color always wins over the environment");
}

#[test]
fn check_and_fmt_report_deep_nesting_and_accept_deep_legal_input() {
    let nest = |depth: usize| format!("bark {}1{}\nwow\n", "(".repeat(depth), ")".repeat(depth));
    let too_deep = scratch("too_deep.doge", &nest(5000));
    for args in [&["check"][..], &["fmt", "--check"][..]] {
        let output = run(args, &too_deep, &[]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{args:?} should report, not crash"
        );
        let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
        assert!(
            stderr.starts_with("very deep. much nest. (error E0212)"),
            "{stderr}"
        );
    }
    let legal = scratch("deep_legal.doge", &nest(190));
    for args in [&["check"][..], &["fmt", "--check"][..]] {
        assert_eq!(run(args, &legal, &[]).status.code(), Some(0), "{args:?}");
    }
}

#[test]
fn check_format_json_covers_manifest_and_dependency_problems() {
    let dir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/json-manifest"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    std::fs::write(dir.join("doge.toml"), "[package]\nname = \"9bad\"\n").expect("manifest");
    std::fs::write(dir.join("main.doge"), "bark 1\nwow\n").expect("entry");
    let output = doge()
        .args(["check", "--format", "json"])
        .current_dir(&dir)
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(1));
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(stdout.starts_with("{\"code\":\"E"), "{stdout}");
    assert!(stdout.contains("doge.toml\",\"range\":{"), "{stdout}");

    std::fs::write(
        dir.join("doge.toml"),
        "[package]\nname = \"app\"\n\n[dependencies]\nlib = { path = \"missing\" }\n",
    )
    .expect("manifest");
    let output = doge()
        .args(["check", "--format=json"])
        .current_dir(&dir)
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(stdout.starts_with("{\"code\":\"E"), "{stdout}");
}

const THREE_ERRORS: &str = "such count = 1\nbark coutn\nbark 1\nbark zebra\nsuch f much a:\n    return a\nwow\nbark f(1, 2)\nwow\n";

#[test]
fn check_reports_every_error_in_one_run_as_text_and_json() {
    let script = scratch("three_errors.doge", THREE_ERRORS);
    let text = run(&["check"], &script, &[]);
    assert_eq!(text.status.code(), Some(1));
    let stderr = String::from_utf8(text.stderr).expect("utf-8 stderr");
    assert_eq!(stderr.matches("(error E0301)").count(), 2, "{stderr}");
    assert_eq!(stderr.matches("(error E0401)").count(), 1, "{stderr}");
    assert!(stderr.find(":2:6").unwrap_or(usize::MAX) < stderr.find(":4:6").unwrap_or(0));
    let json = run(&["check", "--format", "json"], &script, &[]);
    let stdout = String::from_utf8(json.stdout).expect("utf-8 stdout");
    assert_eq!(stdout.lines().count(), 3, "{stdout}");
    assert!(stdout.contains("\"suggestion\":{\"message\":\"did you mean count?\""));
}

#[test]
fn warnings_print_but_pass_unless_denied() {
    let script = scratch("warns.doge", "so nerd\nbark 1\nwow\n");
    let plain = run(&["check"], &script, &[]);
    assert_eq!(plain.status.code(), Some(0));
    let stderr = String::from_utf8(plain.stderr).expect("utf-8 stderr");
    assert!(
        stderr.starts_with("very import. much unused. (warning W0601)"),
        "{stderr}"
    );
    assert!(plain.stdout.is_empty(), "warnings go to stderr");
    let denied = run(&["check", "--deny-warnings"], &script, &[]);
    assert_eq!(denied.status.code(), Some(1));
    assert!(denied.stdout.is_empty());
    let json = run(
        &["check", "--deny-warnings", "--format", "json"],
        &script,
        &[],
    );
    assert_eq!(json.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&json.stdout).contains("\"severity\":\"warning\""));
}

#[test]
fn a_report_past_the_error_limit_says_how_many_it_left_out() {
    let source: String = (0..23)
        .map(|i| format!("bark missing{i}\n"))
        .collect::<String>()
        + "wow\n";
    let script = scratch("many_errors.doge", &source);
    let output = run(&["check"], &script, &[]);
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert_eq!(stderr.matches("(error E0301)").count(), 20);
    assert!(stderr.contains("doge shows the first 20 errors; 3 more errors are not shown"));
    let json = run(&["check", "--format", "json"], &script, &[]);
    assert_eq!(String::from_utf8_lossy(&json.stdout).lines().count(), 23);
}
