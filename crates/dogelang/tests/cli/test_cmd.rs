use std::path::PathBuf;

use crate::common::{cli_fixtures_dir, doge, examples_dir, native};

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
        stdout.contains("ok test_addition") && stdout.contains("ok test_greeting"),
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
        stdout.contains("ok test_uses_top_level_const"),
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
        stdout.contains("ok test_ok"),
        "the passing test still runs, got:\n{stdout}"
    );
    assert!(
        stdout.contains("  FAILED test_broken\n"),
        "should mark the failing test, got:\n{stdout}"
    );
    assert!(
        stdout.contains("---- test_broken (")
            && stdout.contains("very error. much broken. (AssertError)\n")
            && stdout.contains("tests_fail.doge:6:5 in test_broken\n  6 |     amaze 1 == 2, \"one is not two\"\n    |     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ one is not two\n"),
        "should show the failure with its location and a caret, got:\n{stdout}"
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
        stdout.contains("---- test_share_among_nobody (")
            && stdout.contains("very error. much broken. (DivisionByZero)\n"),
        "should name the failing test and its error, got:\n{stdout}"
    );
    assert!(
        stdout.contains(
            "crumbs.doge:2:12 in share\n  2 |     return treats // pups\n    |            ^^^^^^^^^^^^^^ cannot // by zero\n"
        ) && stdout.contains(
            "test_module_error.doge:8:5 in test_share_among_nobody\n  8 |     crumbs.share(6, 0)\n    |     ------------------\n"
        ),
        "should point at the module line that raised, then the test's call, got:\n{stdout}"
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
        stdout.contains("ok test_a")
            && stdout.contains("ok test_b")
            && stdout.contains("ok test_c"),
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
        stdout.contains("ok test_hello") && stdout.contains("1 passed"),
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

/// A fresh scratch directory holding `files`.
fn suite(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/test-cmd")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    for (file, contents) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("scratch dirs");
        std::fs::write(path, contents).expect("write a suite file");
    }
    dir
}

const STATEFUL: &str = "such count = 41\nbark \"from the top level\"\n\n\
    such test_sees_top_level:\n    count += 1\n    amaze count == 42\nwow\n\n\
    such test_loud_failure:\n    bark \"noise from the failure\"\n    amaze count == 1, \"count is not one\"\nwow\n\n\
    such test_quiet_pass:\n    bark \"noise from the pass\"\nwow\n\nwow\n";

fn test_in(dir: &PathBuf, args: &[&str]) -> (Option<i32>, String, String) {
    let output = doge()
        .arg("test")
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

#[test]
fn top_level_code_runs_first_and_only_a_failing_tests_output_shows() {
    let dir = suite("stateful", &[("test_state.doge", STATEFUL)]);
    let (code, stdout, _) = test_in(&dir, &["test_state.doge"]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(stdout.contains("  ok test_sees_top_level\n"), "{stdout}");
    assert!(stdout.contains("  ok test_quiet_pass\n"), "{stdout}");
    assert!(
        stdout.contains("such output:\nnoise from the failure\n"),
        "{stdout}"
    );
    assert!(!stdout.contains("noise from the pass"), "{stdout}");
    assert!(!stdout.contains("from the top level"), "{stdout}");
    assert!(stdout.contains("2 passed, 1 failed."), "{stdout}");

    let (_, stdout, _) = test_in(&dir, &["--nocapture", "test_state.doge"]);
    assert!(
        stdout.contains("from the top level\n") && stdout.contains("noise from the pass\n"),
        "{stdout}"
    );
    assert!(!stdout.contains("such output:"), "{stdout}");
}

#[test]
fn filter_runs_matching_tests_and_refuses_a_filter_that_matches_none() {
    let dir = suite("filter", &[("test_state.doge", STATEFUL)]);
    let (code, stdout, _) = test_in(&dir, &["--filter", "quiet"]);
    assert_eq!(code, Some(0), "{stdout}");
    assert!(stdout.contains("ok test_quiet_pass"), "{stdout}");
    assert!(!stdout.contains("test_loud_failure"), "{stdout}");
    assert!(stdout.contains("1 passed, 2 filtered out."), "{stdout}");

    let (code, _, stderr) = test_in(&dir, &["--filter=nothing_like_this"]);
    assert_eq!(code, Some(1));
    assert!(stderr.starts_with("very empty. much untested."), "{stderr}");
    assert!(
        stderr.contains("no test name contains nothing_like_this"),
        "{stderr}"
    );
}

#[test]
fn no_path_means_the_project_and_walks_skip_hidden_build_and_linked_dirs() {
    let passing = "such test_ok:\n    amaze true\nwow\n\nwow\n";
    let failing = "such test_never_run:\n    amaze false\nwow\n\nwow\n";
    let dir = suite(
        "project",
        &[
            ("doge.toml", "[package]\nname = \"app\"\n"),
            ("tests/test_ok.doge", passing),
            (".hidden/test_bad.doge", failing),
            ("target/test_bad.doge", failing),
        ],
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink(&dir, dir.join("tests/loop")).expect("make a link cycle");
    let inner = dir.join("tests");
    let (code, stdout, stderr) = test_in(&inner, &[]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(stdout.contains("such test: test_ok.doge"), "{stdout}");
    assert!(stdout.contains("1 passed."), "{stdout}");
    assert!(!stdout.contains("test_never_run"), "{stdout}");
}

#[test]
fn junit_reports_every_test_for_ci() {
    let dir = suite(
        "junit",
        &[
            ("test_state.doge", STATEFUL),
            (
                "test_broken.doge",
                "such test_x:\n    amaze nope\nwow\n\nwow\n",
            ),
        ],
    );
    let (code, _, stderr) = test_in(&dir, &["--junit", "report.xml"]);
    assert_eq!(code, Some(1));
    assert!(stderr.contains("very unknown. much name."), "{stderr}");
    let xml = std::fs::read_to_string(dir.join("report.xml")).expect("the report is written");
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites name=\"doge test\" tests=\"4\" failures=\"1\" errors=\"1\""), "{xml}");
    assert!(
        xml.contains("<testsuite name=\"test_state.doge\" tests=\"3\" failures=\"1\""),
        "{xml}"
    );
    assert!(
        xml.contains(
            "<failure message=\"count is not one\" type=\"AssertError\">very error. much broken. \
             (AssertError)\n\n  test_state.doge:"
        ),
        "the failure carries the error report, got:\n{xml}"
    );
    assert!(
        xml.contains("<system-out>noise from the failure\n</system-out>"),
        "{xml}"
    );
    assert!(
        xml.contains("<error message=\"the file did not load\" type=\"CompileError\">"),
        "{xml}"
    );
}

#[test]
fn an_error_in_top_level_code_fails_the_file() {
    let dir = suite(
        "setup",
        &[(
            "test_setup.doge",
            "such xs = []\nbark xs[3]\n\nsuch test_x:\n    amaze true\nwow\n\nwow\n",
        )],
    );
    let (code, stdout, _) = test_in(&dir, &[]);
    assert_eq!(code, Some(1));
    assert!(stdout.contains("  FAILED (top level)\n"), "{stdout}");
    assert!(stdout.contains("IndexOutOfBounds"), "{stdout}");
    assert!(stdout.contains("test_setup.doge:2:6\n"), "{stdout}");
}

/// Ctrl-C stops `doge test` silently, the way it stops a compiled script: the
/// shell sees an interrupted process (exit status 130), even while `gib` waits
/// for a line that never comes.
#[cfg(unix)]
#[test]
fn an_interrupt_stops_the_test_run_silently() {
    interrupt_test_run(
        "test_waits.doge",
        "such test_waits:\n    while true:\n        such _x = 1\nwow\nwow\n",
    );
    interrupt_test_run(
        "test_reads.doge",
        "such test_reads:\n    amaze gib() == none\nwow\nwow\n",
    );
}

#[cfg(unix)]
fn interrupt_test_run(name: &str, source: &str) {
    use std::io::BufRead;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("test-interrupt");
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    let file = dir.join(name);
    std::fs::write(&file, source).expect("write the test file");
    let mut child = doge()
        .arg("test")
        .arg(&file)
        .stdin(Stdio::piped())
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
        "{name}: stopped by SIGINT, 130 to a shell"
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}

/// Two functions in one file may each define a nested function of the same name:
/// each call runs its own, capturing its own parameter (issue #87).
#[test]
fn nested_functions_with_one_name_stay_apart() {
    let outer = "such een much a:\n    such binnen:\n        return \"een {a}\"\n    wow\n    return binnen()\nwow\n\n\
        such twee much b:\n    such binnen:\n        return \"twee {b}\"\n    wow\n    return binnen()\nwow\n\n";
    let two_outer = format!(
        "{outer}such test_een:\n    amaze een(1) == \"een 1\"\nwow\n\n\
         such test_twee:\n    amaze twee(2) == \"twee 2\"\nwow\nwow\n"
    );
    let in_test = format!(
        "{outer}such test_own_binnen:\n    such binnen:\n        return \"test\"\n    wow\n    \
         amaze een(1) == \"een 1\"\n    amaze binnen() == \"test\"\nwow\nwow\n"
    );
    let dir = suite(
        "nested_names",
        &[
            ("test_two_outer.doge", two_outer.as_str()),
            ("test_in_test.doge", in_test.as_str()),
        ],
    );
    let (code, stdout, stderr) = test_in(&dir, &[]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    for name in ["test_een", "test_twee", "test_own_binnen"] {
        assert!(stdout.contains(&format!("ok {name}\n")), "{stdout}");
    }
    assert!(stdout.contains("3 passed."), "{stdout}");
}

#[test]
fn a_test_that_calls_env_exit_fails_and_the_rest_still_run() {
    let source = "so env\n\n\
        such test_quits:\n    pls\n        env.exit(3)\n    oh no err!\n        bark \"caught\"\n    anyway\n        bark \"cleanup\"\n    bark \"after\"\nwow\n\n\
        such test_after:\n    amaze 1 == 1\nwow\n\nwow\n";
    let dir = suite("exits", &[("test_exit.doge", source)]);
    let (code, stdout, _) = test_in(&dir, &["test_exit.doge"]);
    assert_eq!(code, Some(1), "{stdout}");
    assert!(stdout.contains("  FAILED test_quits\n"), "{stdout}");
    assert!(stdout.contains("  ok test_after\n"), "{stdout}");
    assert!(
        stdout.contains("very exit. much early.\n")
            && stdout.contains("^^^^^^^^^^^ env.exit(3) ended the program early\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("such fix: end a test by returning from it"),
        "{stdout}"
    );
    assert!(
        !stdout.contains("caught") && !stdout.contains("cleanup") && !stdout.contains("\nafter\n"),
        "{stdout}"
    );
}

#[test]
fn paths_climb_from_a_subdirectory_and_a_test_with_parameters_is_flagged() {
    let source = "such test_ok:\n    amaze true\nwow\n\nsuch test_takes much a = 1:\n    amaze false\nwow\n\nwow\n";
    let dir = suite(
        "climb",
        &[
            ("doge.toml", "[package]\nname = \"app\"\n"),
            ("test_root.doge", source),
            ("sub/keep.txt", ""),
        ],
    );
    let (code, stdout, stderr) = test_in(&dir.join("sub"), &[]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains(&format!("such test: {}\n", native("../test_root.doge"))),
        "{stdout}"
    );
    assert!(
        stderr.contains(&native(
            "../test_root.doge:5: test_takes takes parameters, so doge test does not run it"
        )),
        "{stderr}"
    );
    let (code, _, stderr) = test_in(&dir, &["--filter", "zzz", "test_root.doge"]);
    assert_eq!(code, Some(1));
    assert!(
        stderr.contains("no test name contains zzz, so the only test was left out"),
        "{stderr}"
    );
}
