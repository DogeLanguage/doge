use crate::common::doge;

/// Drive the interactive REPL by piping a scripted session into it and asserting
/// on the echoed values and printed output.
fn repl_session(input: &str) -> String {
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
    String::from_utf8(output.stdout).expect("utf-8 stdout")
}

#[test]
fn repl_runs_a_session_and_persists_bindings() {
    // Declare a variable, use it, redefine it, and echo a trailing expression —
    // across separate lines, so the session must persist state between them.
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
    // An unknown name reports an error, then the session keeps going.
    let stdout = repl_session("bark nope\nbark 7\nwow\n");
    assert!(
        stdout.contains("7"),
        "the session should continue after an error, got:\n{stdout}"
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
