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

/// Ctrl-C stops `doge test` silently, the way it stops a compiled script: the
/// shell sees an interrupted process (exit status 130).
#[cfg(unix)]
#[test]
fn an_interrupt_stops_the_test_run_silently() {
    use std::io::BufRead;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("test-interrupt");
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    let file = dir.join("test_waits.doge");
    std::fs::write(
        &file,
        "such test_waits:\n    while true:\n        such x = 1\nwow\nwow\n",
    )
    .expect("write the test file");
    let mut child = doge()
        .arg("test")
        .arg(&file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the doge binary should start");
    let mut stdout = std::io::BufReader::new(child.stdout.take().expect("piped stdout"));
    let mut line = String::new();
    while !line.starts_with("such test:") {
        line.clear();
        stdout.read_line(&mut line).expect("read the test's output");
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    let sent = std::process::Command::new("kill")
        .arg("-INT")
        .arg(child.id().to_string())
        .status()
        .expect("kill should run");
    assert!(sent.success());
    let output = child.wait_with_output().expect("doge test should stop");
    assert_eq!(
        output.status.signal(),
        Some(2),
        "stopped by SIGINT, 130 to a shell"
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}
