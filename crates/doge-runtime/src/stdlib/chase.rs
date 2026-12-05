//! Arguments and options are checked before anything is spawned, so a wrong type
//! never leaves a stray process behind.

use std::cell::RefCell;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::rc::Rc;
use std::thread::JoinHandle;
use std::time::Duration;

use crate::args::{needs, seconds_arg};
use crate::display::brief;
use crate::error::{os_problem, DogeError, DogeResult};
use crate::interrupt::{deadline_after, next_wait, INTERRUPT_POLL};
use crate::ordered_map::OrderedMap;
use crate::stdlib::{not_utf8, os_str_arg};
use crate::value::Value;

/// A child gone without an exit status (killed by a signal on a platform that
/// cannot say which).
const NO_EXIT_CODE: i64 = -1;

/// The first pause between checks on a running child; each pause doubles, up to
/// [`INTERRUPT_POLL`].
const FIRST_POLL: Duration = Duration::from_millis(1);

const OPTION_KEYS: &str = "\"timeout\", \"cwd\", \"env\", or \"bytes\"";

#[derive(Default)]
struct RunOptions {
    timeout: Option<(Duration, Value)>,
    cwd: Option<String>,
    env: Vec<(String, Option<String>)>,
    bytes: bool,
}

/// Returns `{"code": Int, "stdout": Str, "stderr": Str}` (Bytes for both with
/// `"bytes": true`). Failing to launch, a timeout, or text output that is not
/// UTF-8 is a catchable `IOError`.
pub fn chase_run(cmd: &Value, args: &Value, stdin: &Value, opts: &Value) -> DogeResult {
    let cmd = os_str_arg("chase.run", "the command", cmd)?;
    let args = arg_list(args)?;
    let stdin = stdin_bytes(stdin)?;
    let opts = run_options(opts)?;

    let mut command = Command::new(cmd);
    command.args(&args);
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());
    command.stdin(match stdin {
        Some(_) => Stdio::piped(),
        None => Stdio::null(),
    });
    if let Some(cwd) = &opts.cwd {
        if !Path::new(cwd).is_dir() {
            return Err(DogeError::io_error(format!(
                "chase.run cannot run {cmd} in {cwd}: that directory does not exist"
            )));
        }
        command.current_dir(cwd);
    }
    for (name, value) in &opts.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }

    let mut child = command
        .spawn()
        .map_err(|err| DogeError::io_error(format!("cannot run {cmd}: {}", os_problem(&err))))?;

    // Write stdin concurrently to avoid pipe deadlock; an early-closing child
    // produces a normal broken pipe, so the writer ignores write errors.
    if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
        std::thread::spawn(move || {
            let _ = pipe.write_all(&data);
        });
    }
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());

    let status = wait_for(&mut child, opts.timeout.as_ref(), cmd)?
        .map_err(|err| DogeError::io_error(format!("cannot run {cmd}: {}", os_problem(&err))))?;

    let collect = |reader: JoinHandle<Vec<u8>>| reader.join().unwrap_or_default();
    let (stdout, stderr) = (collect(stdout), collect(stderr));
    let output = |stream: &str, bytes: Vec<u8>| -> DogeResult {
        if opts.bytes {
            return Ok(Value::bytes(bytes));
        }
        String::from_utf8(bytes).map(Value::str).map_err(|err| {
            DogeError::io_error(format!(
                "chase.run: {cmd} wrote {stream} that is {}",
                not_utf8(err.as_bytes())
            ))
            .with_hint("pass {\"bytes\": true} to get its output as Bytes")
        })
    };
    let stdout = output("stdout", stdout)?;
    let stderr = output("stderr", stderr)?;

    let mut result = OrderedMap::new();
    result.insert("code".to_string(), Value::int(exit_code(status)));
    result.insert("stdout".to_string(), stdout);
    result.insert("stderr".to_string(), stderr);
    Ok(Value::dict(result))
}

/// Reads a pipe to its end on its own thread, so a child filling one pipe never
/// blocks on the other.
fn drain(pipe: Option<impl Read + Send + 'static>) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut out);
        }
        out
    })
}

/// Waits for the child, killing it once the timeout passes or an interrupt
/// arrives. The standard library has no timed wait, so this checks back with
/// growing pauses.
fn wait_for(
    child: &mut Child,
    timeout: Option<&(Duration, Value)>,
    cmd: &str,
) -> DogeResult<std::io::Result<ExitStatus>> {
    let deadline = timeout.and_then(|(limit, _)| deadline_after(*limit));
    let mut pause = FIRST_POLL;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(Ok(status)),
            Ok(None) => {}
            Err(err) => return Ok(Err(err)),
        }
        let slice = match next_wait(deadline) {
            Ok(Some(slice)) => slice,
            Ok(None) => {
                stop(child);
                return Err(ran_past(cmd, timeout));
            }
            Err(interrupted) => {
                stop(child);
                return Err(interrupted);
            }
        };
        std::thread::sleep(pause.min(slice));
        pause = pause.saturating_mul(2).min(INTERRUPT_POLL);
    }
}

/// Only a timeout sets a deadline, so `timeout` is always there to name.
fn ran_past(cmd: &str, timeout: Option<&(Duration, Value)>) -> DogeError {
    let limit = timeout.map_or_else(String::new, |(limit, secs)| {
        let unit = if *limit == Duration::from_secs(1) {
            "second"
        } else {
            "seconds"
        };
        format!(" of {} {unit}", brief(secs))
    });
    DogeError::io_error(format!(
        "chase.run: {cmd} ran past its timeout{limit}, so it was stopped"
    ))
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// A child killed by a signal reports minus the signal number on Unix, as
/// Python's `subprocess` does.
fn exit_code(status: ExitStatus) -> i64 {
    if let Some(code) = status.code() {
        return i64::from(code);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return i64::from(signal).saturating_neg();
        }
    }
    NO_EXIT_CODE
}

fn arg_list(args: &Value) -> DogeResult<Vec<String>> {
    let items = match args {
        Value::List(items) => items.borrow(),
        _ => return Err(needs("chase.run", "a List of Str for its args", args)),
    };
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        match item {
            Value::Str(_) => {
                out.push(os_str_arg("chase.run", &format!("argument {i}"), item)?.to_string())
            }
            other => {
                return Err(DogeError::type_error(format!(
                    "chase.run needs a List of Str for its args, got {} element",
                    other.describe()
                )))
            }
        }
    }
    Ok(out)
}

fn stdin_bytes(stdin: &Value) -> DogeResult<Option<Vec<u8>>> {
    match stdin {
        Value::Str(s) => Ok(Some(s.as_bytes().to_vec())),
        Value::Bytes(b) => Ok(Some(b.to_vec())),
        Value::None => Ok(None),
        other => Err(needs(
            "chase.run",
            "a Str, Bytes, or none for its stdin",
            other,
        )),
    }
}

fn run_options(opts: &Value) -> DogeResult<RunOptions> {
    let entries = match opts {
        Value::None => return Ok(RunOptions::default()),
        Value::Dict(entries) => Rc::clone(entries),
        other => return Err(needs("chase.run", "a Dict for its options", other)),
    };
    let mut options = RunOptions::default();
    for (key, value) in entries.borrow().iter() {
        match key.as_text().unwrap_or_default() {
            "timeout" if matches!(value, Value::None) => {}
            "timeout" => {
                let limit = seconds_arg("chase.run timeout", value)?;
                if limit.is_zero() {
                    return Err(DogeError::value_error(
                        "chase.run needs a positive timeout in seconds, or none for no timeout, got 0",
                    ));
                }
                options.timeout = Some((limit, value.clone()));
            }
            "cwd" if matches!(value, Value::None) => {}
            "cwd" => options.cwd = Some(os_str_arg("chase.run", "the cwd", value)?.to_string()),
            "env" => options.env = env_changes(value)?,
            "bytes" => match value {
                Value::Bool(flag) => options.bytes = *flag,
                other => return Err(needs("chase.run bytes option", "a Bool", other)),
            },
            _ => {
                return Err(DogeError::value_error(format!(
                    "chase.run got an unknown option {key}, expected {OPTION_KEYS}"
                )))
            }
        }
    }
    Ok(options)
}

/// Each name is set to its Str value, or removed when the value is `none`.
fn env_changes(value: &Value) -> DogeResult<Vec<(String, Option<String>)>> {
    let entries: Rc<RefCell<OrderedMap>> = match value {
        Value::Dict(entries) => Rc::clone(entries),
        other => return Err(needs("chase.run env option", "a Dict", other)),
    };
    let mut changes = Vec::new();
    for (key, value) in entries.borrow().iter() {
        let Some(name) = key.as_text() else {
            return Err(needs("chase.run env option", "Str names", &key.to_value()));
        };
        if name.is_empty() || name.contains(['=', '\0']) {
            return Err(DogeError::value_error(format!(
                "chase.run needs environment variable names that are not empty and have no = or NUL, got \"{name}\""
            )));
        }
        let value = match value {
            Value::None => None,
            Value::Str(_) => {
                Some(os_str_arg("chase.run", &format!("the value of {name}"), value)?.to_string())
            }
            other => {
                return Err(needs(
                    format_args!("chase.run env {name}"),
                    "a Str, or none to remove it",
                    other,
                ))
            }
        };
        changes.push((name.to_string(), value));
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::error::ErrorKind;
    use bigdecimal::ToPrimitive;

    fn run(cmd: &str, args: &[&str], stdin: Value) -> DogeResult {
        run_with(cmd, args, stdin, &[])
    }

    fn run_with(cmd: &str, args: &[&str], stdin: Value, opts: &[(&str, Value)]) -> DogeResult {
        let args = Value::list(args.iter().map(Value::str).collect());
        let opts = if opts.is_empty() {
            Value::None
        } else {
            let mut map = OrderedMap::new();
            for (key, value) in opts {
                map.insert((*key).to_string(), value.clone());
            }
            Value::dict(map)
        };
        chase_run(&Value::str(cmd), &args, &stdin, &opts)
    }

    fn assert_str(dict: &Value, key: &str, expected: &str) {
        match dict {
            Value::Dict(entries) => match entries.borrow().get_str(key) {
                Some(Value::Str(s)) => assert_eq!(&**s, expected, "{key}"),
                other => panic!("expected a Str {key}, got {other:?}"),
            },
            _ => panic!("expected a dict"),
        }
    }

    fn assert_code(dict: &Value, expected: i64) {
        match dict {
            Value::Dict(entries) => match entries.borrow().get_str("code") {
                Some(Value::Int(n)) => assert_eq!(n.to_i64().unwrap(), expected, "code"),
                other => panic!("expected an Int code, got {other:?}"),
            },
            _ => panic!("expected a dict"),
        }
    }

    #[test]
    fn captures_stdout_and_a_zero_code() {
        let out = run("printf", &["much wow"], Value::None).unwrap();
        assert_code(&out, 0);
        assert_str(&out, "stdout", "much wow");
        assert_str(&out, "stderr", "");
    }

    #[test]
    fn passes_arguments_through() {
        let out = run("printf", &["%s-%s", "such", "wow"], Value::None).unwrap();
        assert_str(&out, "stdout", "such-wow");
    }

    #[test]
    fn feeds_stdin_to_the_child() {
        let out = run("cat", &[], Value::str("such stdin")).unwrap();
        assert_str(&out, "stdout", "such stdin");
    }

    #[test]
    fn a_child_that_ignores_stdin_does_not_hang_or_error() {
        let out = run("true", &[], Value::str("wasted input")).unwrap();
        assert_code(&out, 0);
    }

    #[test]
    fn reports_a_nonzero_exit_code() {
        let out = run("false", &[], Value::None).unwrap();
        assert_code(&out, 1);
    }

    #[test]
    fn a_missing_program_is_a_catchable_io_error() {
        let err = run("doge-no-such-prog-xyz", &[], Value::None).unwrap_err();
        assert_eq!(err.kind, ErrorKind::IOError);
    }

    #[test]
    fn a_non_str_command_is_a_type_error() {
        let err = chase_run(
            &Value::int(1),
            &Value::list(vec![]),
            &Value::None,
            &Value::None,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
    }

    #[test]
    fn non_list_args_is_a_type_error() {
        let err = chase_run(
            &Value::str("echo"),
            &Value::int(1),
            &Value::None,
            &Value::None,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
    }

    #[test]
    fn a_non_str_args_element_is_a_type_error() {
        let args = Value::list(vec![Value::int(1)]);
        let err = chase_run(&Value::str("echo"), &args, &Value::None, &Value::None).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(
            err.message,
            "chase.run needs a List of Str for its args, got an Int element"
        );
    }

    #[test]
    fn a_non_str_non_none_stdin_is_a_type_error() {
        let err = chase_run(
            &Value::str("cat"),
            &Value::list(vec![]),
            &Value::int(1),
            &Value::None,
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
    }

    fn message(result: DogeResult) -> String {
        result.unwrap_err().message
    }

    #[test]
    fn a_timeout_kills_the_child_and_is_catchable() {
        let started = Instant::now();
        let err = run_with(
            "sleep",
            &["5"],
            Value::None,
            &[("timeout", Value::Float(0.2))],
        )
        .unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(err.kind, ErrorKind::IOError);
        assert_eq!(
            err.message,
            "chase.run: sleep ran past its timeout of 0.2 seconds, so it was stopped"
        );
        let quick = run_with("true", &[], Value::None, &[("timeout", Value::int(5))]).unwrap();
        assert_code(&quick, 0);
    }

    /// Unix only: on Windows `pwd` answers with its own path dialect.
    #[cfg(unix)]
    #[test]
    fn cwd_and_env_shape_the_childs_world() {
        let dir = std::env::temp_dir();
        let out = run_with(
            "pwd",
            &[],
            Value::None,
            &[("cwd", Value::str(dir.to_string_lossy()))],
        )
        .unwrap();
        let canonical = dir.canonicalize().unwrap();
        match &out {
            Value::Dict(entries) => match entries.borrow().get_str("stdout") {
                Some(Value::Str(s)) => {
                    assert_eq!(Path::new(s.trim_end()).canonicalize().unwrap(), canonical)
                }
                other => panic!("expected a Str stdout, got {other:?}"),
            },
            _ => panic!("expected a dict"),
        }
        let mut env = OrderedMap::new();
        env.insert("DOGE_CHASE_TEST".to_string(), Value::str("much env"));
        env.insert("HOME".to_string(), Value::None);
        let out = run_with(
            "sh",
            &[
                "-c",
                "printf '%s|%s' \"$DOGE_CHASE_TEST\" \"${HOME-unset}\"",
            ],
            Value::None,
            &[("env", Value::dict(env))],
        )
        .unwrap();
        assert_str(&out, "stdout", "much env|unset");
        let err = run_with(
            "true",
            &[],
            Value::None,
            &[("cwd", Value::str("/no/such/dir/kabosu"))],
        );
        assert_eq!(err.unwrap_err().kind, ErrorKind::IOError);
    }

    #[test]
    fn bytes_mode_keeps_output_that_is_not_text() {
        let raw = run_with(
            "printf",
            &["a\\377b"],
            Value::None,
            &[("bytes", Value::Bool(true))],
        )
        .unwrap();
        match &raw {
            Value::Dict(entries) => assert!(matches!(
                entries.borrow().get_str("stdout"),
                Some(Value::Bytes(b)) if b[..] == [b'a', 0xff, b'b']
            )),
            _ => panic!("expected a dict"),
        }
        assert_eq!(
            message(run("printf", &["a\\377b"], Value::None)),
            "chase.run: printf wrote stdout that is not valid UTF-8 text (byte 1 is not part of a character)"
        );
        let echoed = run_with(
            "cat",
            &[],
            Value::bytes([0xffu8, 0]),
            &[("bytes", Value::Bool(true))],
        )
        .unwrap();
        match &echoed {
            Value::Dict(entries) => assert!(matches!(
                entries.borrow().get_str("stdout"),
                Some(Value::Bytes(b)) if b[..] == [0xff, 0]
            )),
            _ => panic!("expected a dict"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_killed_child_reports_minus_the_signal() {
        let out = run("sh", &["-c", "kill -9 $$"], Value::None).unwrap();
        assert_code(&out, -9);
    }

    #[test]
    fn bad_options_and_nul_arguments_are_caught_before_spawning() {
        assert_eq!(
            message(run_with("true", &[], Value::None, &[("nope", Value::None)])),
            "chase.run got an unknown option \"nope\", expected \"timeout\", \"cwd\", \"env\", or \"bytes\""
        );
        assert_eq!(
            message(run_with(
                "true",
                &[],
                Value::None,
                &[("timeout", Value::int(0))]
            )),
            "chase.run needs a positive timeout in seconds, or none for no timeout, got 0"
        );
        assert_eq!(
            message(run("echo", &["a\0b"], Value::None)),
            "chase.run: argument 0 contains a NUL character (\\0), which the operating system cannot take"
        );
        let err = chase_run(
            &Value::str("true"),
            &Value::list(vec![]),
            &Value::None,
            &Value::int(1),
        );
        assert_eq!(err.unwrap_err().kind, ErrorKind::TypeError);
    }
}
