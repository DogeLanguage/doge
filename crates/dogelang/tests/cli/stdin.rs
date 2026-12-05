//! Scripts read from stdin: `doge bark -` and a bare `doge` with a piped stdin.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use crate::common::{doge, doge_cached};

fn piped(mut command: Command, input: &str) -> Output {
    let mut child = command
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
        .expect("write the script");
    child.wait_with_output().expect("doge should finish")
}

const SCRIPT: &str = "so env\nbark \"much stdin {env.args()}\"\nwow\n";

#[test]
fn bark_dash_runs_stdin_on_both_engines() {
    let mut interpreted = doge();
    interpreted.env("DOGE_INTERP", "1").args(["bark", "-", "a"]);
    let mut compiled = doge_cached();
    compiled.args(["bark", "-", "a"]);
    for command in [interpreted, compiled] {
        let output = piped(command, SCRIPT);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"much stdin [\"a\"]\n");
    }
}

#[test]
fn a_bare_doge_with_piped_stdin_runs_it_as_a_script() {
    let mut command = doge();
    command.env("DOGE_INTERP", "1");
    let output = piped(command, "bark 42\nwow\n");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"42\n", "no REPL banner or prompts");

    let mut command = doge();
    command.env("DOGE_INTERP", "1");
    let output = piped(command, "bark nope\nwow\n");
    assert_eq!(output.status.code(), Some(1), "an error fails the run");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("<stdin>:1:6"), "named <stdin>: {stderr}");
}

#[test]
fn check_dash_checks_stdin() {
    let mut command = doge();
    command.args(["check", "-"]);
    let output = piped(command, "bark 1\nwow\n");
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
}

/// A `gib` line that is not UTF-8 text is a catchable `IOError` naming the
/// byte, as `env.slurp` does, and the next line still reads.
#[test]
fn gib_names_the_byte_of_a_line_that_is_not_text_on_both_engines() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gib_not_text");
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    let script = dir.join("lines.doge");
    std::fs::write(
        &script,
        "bark gib()\npls\n    bark gib()\noh no err!\n    bark err.type + \": \" + err.message\nbark gib()\nwow\n",
    )
    .expect("write the script");
    for interpreted in [false, true] {
        let mut command = doge_cached();
        command.arg("bark").arg(&script);
        if interpreted {
            command.env("DOGE_INTERP", "1");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the doge binary should start");
        child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(b"fine\na\xffb\nafter\n")
            .expect("write the input");
        let output = child.wait_with_output().expect("doge should finish");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "fine\nIOError: could not read input: it is not valid UTF-8 text (byte 1 is not part of a character)\nafter\n",
            "interpreted: {interpreted}, stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
