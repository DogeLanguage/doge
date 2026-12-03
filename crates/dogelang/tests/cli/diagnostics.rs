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
