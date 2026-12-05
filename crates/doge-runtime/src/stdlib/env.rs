use std::io::{self, Write as _};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::OnceLock;

use bigdecimal::ToPrimitive;

use crate::args::needs;
use crate::display::brief_int;
use crate::error::{DogeError, DogeResult};
use crate::stdlib::{not_utf8, os_str_arg};
use crate::value::Value;

/// Excludes the program name. Unset reads back as no arguments.
static SCRIPT_ARGS: OnceLock<Vec<String>> = OnceLock::new();

/// Called once at startup by the compiled `main` or the interpreter's file
/// runner. Any later call is ignored, so the arguments are fixed for the run.
pub fn set_script_args(args: Vec<String>) {
    let _ = SCRIPT_ARGS.set(args);
}

pub fn env_args() -> DogeResult {
    let args = SCRIPT_ARGS
        .get()
        .map(|args| args.iter().map(Value::str).collect())
        .unwrap_or_default();
    Ok(Value::list(args))
}

/// `none` when the variable is unset. A name no variable can have, or a value
/// that is not UTF-8 text, is a `ValueError` rather than a `none` that would read
/// as unset.
pub fn env_get(name: &Value) -> DogeResult {
    let name = os_str_arg("env.get", "the name", name)?;
    if name.is_empty() || name.contains('=') {
        return Err(DogeError::value_error(format!(
            "env.get needs a variable name that is not empty and has no =, got \"{name}\""
        )));
    }
    match std::env::var_os(name).map(|value| value.into_string()) {
        None => Ok(Value::None),
        Some(Ok(value)) => Ok(Value::str(value)),
        Some(Err(_)) => Err(DogeError::value_error(format!(
            "env.get: {name} is set, but its value is not valid UTF-8 text, so no Str can hold it"
        ))),
    }
}

/// While set (`doge test` and `doge repl` set it), `env.exit` unwinds the
/// program instead of ending the process, so the runner can fail the test that
/// called it and the REPL can save its history before it ends.
static TRAP_EXIT: AtomicBool = AtomicBool::new(false);

/// The code a trapped `env.exit` asked for, or [`NO_EXIT`].
static TRAPPED_EXIT: AtomicI32 = AtomicI32::new(NO_EXIT);

const NO_EXIT: i32 = -1;

/// Whether `env.exit` unwinds (`true`) or ends the process (`false`, the default).
pub fn trap_exit(on: bool) {
    TRAP_EXIT.store(on, Ordering::SeqCst);
}

/// The code a trapped `env.exit` asked for since the last call, clearing it.
pub fn take_exit() -> Option<u8> {
    u8::try_from(TRAPPED_EXIT.swap(NO_EXIT, Ordering::SeqCst)).ok()
}

/// Whether a trapped `env.exit` is unwinding the program.
pub fn exiting() -> bool {
    TRAPPED_EXIT.load(Ordering::SeqCst) != NO_EXIT
}

/// Unwinds code a trapped `env.exit` is ending: a pup stops too.
pub(crate) fn check_exit() -> DogeResult<()> {
    match u8::try_from(TRAPPED_EXIT.load(Ordering::SeqCst)) {
        Ok(code) => Err(exit_error(code)),
        Err(_) => Ok(()),
    }
}

/// The REPL ends without showing it, so the hint speaks to a test.
fn exit_error(code: u8) -> DogeError {
    DogeError::value_error(format!("env.exit({code}) ended the program early"))
        .with_hint("end a test by returning from it, or fail it with amaze or bonk")
}

/// Ends the process with `code` (`0` when it is `none`) after writing out
/// everything printed so far. `pls` cannot catch it.
pub fn env_exit(code: &Value) -> DogeResult {
    let code = match code {
        Value::None => 0,
        Value::Int(n) => n.to_u8().ok_or_else(|| {
            DogeError::value_error(format!("an exit code is 0 to 255, got {}", brief_int(n)))
                .with_hint("use a code from 0 to 255")
        })?,
        other => return Err(needs("env.exit", "an Int code", other)),
    };
    if TRAP_EXIT.load(Ordering::SeqCst) {
        TRAPPED_EXIT.store(i32::from(code), Ordering::SeqCst);
        return Err(exit_error(code));
    }
    let _ = crate::stdout::flush_stdout();
    std::process::exit(i32::from(code))
}

/// `x` as `bark` shows it, and a newline, on stderr. What was printed before it
/// is written out first, so the two streams keep their order on one terminal.
pub fn env_whine(x: &Value, engine: &mut dyn crate::functions::Engine) -> DogeResult {
    let text = crate::display::display(x, engine)?;
    crate::stdout::flush_stdout()?;
    writeln!(io::stderr().lock(), "{text}").map_err(|err| {
        DogeError::io_error(format!(
            "could not write to stderr: {}",
            crate::error::os_problem(&err)
        ))
    })?;
    Ok(Value::None)
}

/// All the standard input `gib` has not read, as one Str: `""` at the end of
/// input. Input that is not UTF-8 text is a catchable `IOError`.
pub fn env_slurp() -> DogeResult {
    let read = crate::stdin::read_all()?;
    crate::interrupt::check_interrupt()?;
    let bytes = read.map_err(|err| {
        DogeError::io_error(format!(
            "could not read input: {}",
            crate::error::os_problem(&err)
        ))
    })?;
    String::from_utf8(bytes).map(Value::str).map_err(|err| {
        DogeError::io_error(format!(
            "could not read input: it is {}",
            not_utf8(err.as_bytes())
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_default_to_empty() {
        match env_args().unwrap() {
            Value::List(items) => assert!(items.borrow().is_empty()),
            _ => panic!("expected a list"),
        }
    }

    #[test]
    fn a_name_no_variable_can_have_is_a_value_error() {
        for bad in ["", "A=B", "A\0B"] {
            let err = env_get(&Value::str(bad)).unwrap_err();
            assert_eq!(err.kind, crate::error::ErrorKind::ValueError, "{bad:?}");
        }
    }

    #[test]
    fn get_of_an_unset_variable_is_none() {
        let unset = Value::str("DOGE_SURELY_UNSET_VARIABLE_KABOSU");
        assert!(matches!(env_get(&unset).unwrap(), Value::None));
    }

    #[test]
    fn an_exit_code_outside_a_byte_is_refused() {
        let err = env_exit(&Value::int(300)).unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::ValueError);
        assert_eq!(err.message, "an exit code is 0 to 255, got 300");
        let err = env_exit(&Value::str("1")).unwrap_err();
        assert_eq!(err.message, "env.exit needs an Int code, got a Str");
    }
}
