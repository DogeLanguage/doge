use crate::common::doge;

fn repl_session(input: &str) -> String {
    repl_output(input).0
}

/// `(stdout, stderr)` of a `doge repl` fed `input`.
fn repl_output(input: &str) -> (String, String) {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = doge()
        .arg("repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the doge binary should start");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(input.as_bytes())
        .expect("write the session");
    let output = child.wait_with_output().expect("the repl should finish");
    (
        String::from_utf8(output.stdout).expect("utf-8 stdout"),
        String::from_utf8(output.stderr).expect("utf-8 stderr"),
    )
}

#[test]
fn repl_runs_a_session_and_persists_bindings() {
    let stdout = repl_session("such x = 20\nbark x + 1\nsuch x = 100\nx * 2\nwow\n");
    assert!(
        stdout.contains("21"),
        "bark should print 21, got:\n{stdout}"
    );
    assert!(
        stdout.contains("200"),
        "the trailing expression should echo 200 after redefinition, got:\n{stdout}"
    );
}

#[test]
fn repl_recovers_after_an_error() {
    let stdout = repl_session("bark nope\nbark 7\nwow\n");
    assert!(
        stdout.contains("7"),
        "the session should continue after an error, got:\n{stdout}"
    );
}

#[test]
fn repl_reports_a_runtime_error_like_an_uncaught_one() {
    let (_, stderr) = repl_output("bark 1\nbark 1 // 0\nwow\n");
    assert!(
        stderr.contains(
            "very error. much broken. (DivisionByZero)\n\n  <repl>:1:6\n  1 | bark 1 // 0\n    |      ^^^^^^ cannot // by zero\n"
        ),
        "a runtime error should use the uncaught report from docs/ERRORS.md, got:\n{stderr}"
    );
}

#[test]
fn repl_rejects_a_float_literal_past_the_float_range() {
    let (_, stderr) = repl_output(&format!("bark {}.0\nbark 7\nwow\n", "9".repeat(400)));
    assert!(
        stderr.starts_with("very float. much big. (error E0111)\n\n  <repl>:1:6\n"),
        "a Float literal past the Float range should be a diagnostic, got:\n{stderr}"
    );
    assert!(
        stderr.contains("^ this Float is past the largest Float (about 1.8e308)"),
        "got:\n{stderr}"
    );
}

#[test]
fn repl_names_the_import_line_and_how_to_run_a_user_module() {
    let (_, stderr) = repl_output("if true:\n    bark 1 // 0\n\nso mylib\nwow\n");
    assert!(
        stderr.contains(
            "  <repl>:1:1\n  1 | so mylib\n    | ^^^^^^^^ the repl can import only stdlib modules, \
             not mylib: run the file with doge bark <script>.doge to use it\n"
        ),
        "a user-module import should point at its own line, got:\n{stderr}"
    );
}

#[test]
fn repl_says_how_to_run_pack_zoom() {
    let (_, stderr) = repl_output("so pack\npack.zoom(len, [[1]])\nwow\n");
    assert!(
        stderr.contains(
            "pack.zoom cannot start a pup in the repl: run the file with doge bark <script>.doge \
             to use it"
        ),
        "pack.zoom in the repl should name the fix, got:\n{stderr}"
    );
}

#[test]
fn repl_rejects_a_keyword_argument_on_a_method_before_running_it() {
    // A build rejects `xs.append(x = 1)`; the REPL's check does too, so the append
    // never runs and the list keeps one item.
    let stdout = repl_session("such xs = [1]\nxs.append(x = 2)\nbark len(xs)\nwow\n");
    assert!(
        stdout.contains('1') && !stdout.contains('2'),
        "the rejected append must not run, got:\n{stdout}"
    );
}

#[test]
fn a_bare_doge_starts_the_repl() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = doge()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the doge binary should start");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"bark 42\nwow\n")
        .expect("write the session");
    let output = child.wait_with_output().expect("the repl should finish");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("42"),
        "a bare `doge` should start the repl, got:\n{stdout}"
    );
}
