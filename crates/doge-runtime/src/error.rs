use std::fmt;
use std::io;
use std::process::ExitCode;
use std::rc::Rc;

use crate::value::Value;

/// Past this call depth the runtime raises a catchable
/// [`ErrorKind::RecursionLimit`].
pub const RECURSION_LIMIT: usize = 1000;

/// The stack every thread that runs Doge code gets, so `RECURSION_LIMIT`, not a
/// stack overflow, is what stops runaway recursion.
pub const BIG_STACK_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    TypeError,
    DivisionByZero,
    /// An Int or Decimal result past the per-number size limit, a sequence
    /// repetition too large to materialize, or a non-finite Float narrowed to an
    /// Int. Int arithmetic below the limit never wraps.
    Overflow,
    IndexOutOfBounds,
    KeyError,
    /// The right type but an unusable value, e.g. `int("dog")`.
    ValueError,
    IOError,
    /// A missing field or method, or a method call on a type that has no methods.
    AttrError,
    /// `bonk` of anything but a caught `Error`.
    Bonk,
    AssertError,
    RecursionLimit,
}

impl ErrorKind {
    /// The name `err.type` reads.
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::TypeError => "TypeError",
            ErrorKind::DivisionByZero => "DivisionByZero",
            ErrorKind::Overflow => "Overflow",
            ErrorKind::IndexOutOfBounds => "IndexOutOfBounds",
            ErrorKind::KeyError => "KeyError",
            ErrorKind::ValueError => "ValueError",
            ErrorKind::IOError => "IOError",
            ErrorKind::AttrError => "AttrError",
            ErrorKind::Bonk => "Bonk",
            ErrorKind::AssertError => "AssertError",
            ErrorKind::RecursionLimit => "RecursionLimit",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorLocation {
    pub file: Rc<str>,
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DogeError {
    pub kind: ErrorKind,
    pub message: String,
    /// Set only by `bonk err`, so a re-raised error keeps its original location.
    /// A fresh error has `None`; the catch site supplies the location in
    /// [`error_value`].
    pub location: Option<ErrorLocation>,
}

impl DogeError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        DogeError {
            kind,
            message: message.into(),
            location: None,
        }
    }

    pub fn type_error(message: impl Into<String>) -> Self {
        DogeError::new(ErrorKind::TypeError, message)
    }

    pub fn division_by_zero(message: impl Into<String>) -> Self {
        DogeError::new(ErrorKind::DivisionByZero, message)
    }

    pub fn overflow(message: impl Into<String>) -> Self {
        DogeError::new(ErrorKind::Overflow, message)
    }

    pub fn index_out_of_bounds(message: impl Into<String>) -> Self {
        DogeError::new(ErrorKind::IndexOutOfBounds, message)
    }

    pub fn key_error(message: impl Into<String>) -> Self {
        DogeError::new(ErrorKind::KeyError, message)
    }

    pub fn value_error(message: impl Into<String>) -> Self {
        DogeError::new(ErrorKind::ValueError, message)
    }

    pub fn attr_error(message: impl Into<String>) -> Self {
        DogeError::new(ErrorKind::AttrError, message)
    }

    pub fn io_error(message: impl Into<String>) -> Self {
        DogeError::new(ErrorKind::IOError, message)
    }
}

impl fmt::Display for DogeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for DogeError {}

#[derive(Debug)]
pub struct ErrorData {
    pub kind: ErrorKind,
    pub message: Rc<str>,
    pub file: Rc<str>,
    pub line: u32,
}

/// `bonk err` re-raises a caught `Error` with its type, message, and original
/// location; any other value raises a `Bonk` whose message is what `bark` would
/// print.
pub fn bonk_error(value: &Value) -> DogeError {
    match value {
        Value::Error(e) => DogeError {
            kind: e.kind,
            message: e.message.to_string(),
            location: Some(ErrorLocation {
                file: e.file.clone(),
                line: e.line,
            }),
        },
        _ => DogeError::new(ErrorKind::Bonk, value.to_string()),
    }
}

const ASSERT_DEFAULT_MESSAGE: &str = "such amaze. much false.";

pub fn assert_error(message: Option<&Value>) -> DogeError {
    let text = match message {
        Some(value) => value.to_string(),
        None => ASSERT_DEFAULT_MESSAGE.to_string(),
    };
    DogeError::new(ErrorKind::AssertError, text)
}

/// The value bound by `oh no err!`. A re-raised error keeps its embedded
/// location; a fresh one takes the catch site's `file`/`line`.
pub fn error_value(err: &DogeError, file: &str, line: u32) -> Value {
    let (file, line) = match &err.location {
        Some(loc) => (loc.file.clone(), loc.line),
        None => (Rc::from(file), line),
    };
    Value::error(err.kind, &err.message, file, line)
}

/// A field other than `type`, `message`, `file`, or `line` is a catchable
/// [`ErrorKind::AttrError`].
pub fn error_field(err: &ErrorData, name: &str) -> DogeResult {
    match name {
        "type" => Ok(Value::str(err.kind.as_str())),
        "message" => Ok(Value::str(&err.message)),
        "file" => Ok(Value::str(&err.file)),
        "line" => Ok(Value::int(err.line)),
        _ => Err(DogeError::attr_error(format!(
            "an Error has no field {name}"
        ))),
    }
}

/// Pairs with [`exit_call`].
pub fn enter_call(depth: &mut usize) -> DogeResult<()> {
    if *depth >= RECURSION_LIMIT {
        return Err(DogeError::new(
            ErrorKind::RecursionLimit,
            format!("too much recursion: more than {RECURSION_LIMIT} calls deep"),
        ));
    }
    *depth += 1;
    Ok(())
}

pub fn exit_call(depth: &mut usize) {
    *depth = depth.saturating_sub(1);
}

pub type DogeResult<T = crate::Value> = Result<T, DogeError>;

/// What went wrong in an I/O error, in words a Doge user can act on: the
/// operating system's own text without its `(os error N)` tag, or a plain phrase
/// for the errors Rust itself raises, whose wording names Rust's types.
pub(crate) fn os_problem(err: &io::Error) -> String {
    if err.raw_os_error().is_some() {
        let text = err.to_string();
        return match text.rfind(" (os error ") {
            Some(tag) => text[..tag].to_string(),
            None => text,
        };
    }
    match err.kind() {
        io::ErrorKind::NotFound => "not found",
        io::ErrorKind::PermissionDenied => "permission denied",
        io::ErrorKind::AlreadyExists => "it already exists",
        io::ErrorKind::InvalidData => "the data is not valid UTF-8 text",
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "it timed out",
        io::ErrorKind::UnexpectedEof => "the data ended early",
        io::ErrorKind::WriteZero => "nothing more could be written",
        io::ErrorKind::BrokenPipe
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted => "the connection was cut off",
        io::ErrorKind::Unsupported => "this system does not support it",
        io::ErrorKind::OutOfMemory => "there is not enough memory",
        _ => "the operating system refused",
    }
    .to_string()
}

const UNCAUGHT_HEADLINE: &str = "very error. much broken.";

/// `lines` is the source of the file the error was raised in.
pub fn uncaught_report(err: &DogeError, path: &str, lines: &[&str], line: u32) -> String {
    let source = lines
        .get((line as usize).saturating_sub(1))
        .copied()
        .unwrap_or("");
    format!("{UNCAUGHT_HEADLINE}\n\n  {path}:{line}\n    {source}\n  {err}")
}

/// Ends a program: writes out its buffered output, then reports an uncaught
/// error (or a failure to write that output) on stderr.
pub fn finish_run(result: DogeResult<()>, path: &str, lines: &[&str], line: u32) -> ExitCode {
    let result = result.and_then(|()| crate::stdout::flush_stdout());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = crate::stdout::flush_stdout();
            eprintln!("{}", uncaught_report(&err, path, lines, line));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncaught_report_points_at_the_line() {
        let err = DogeError::type_error("much wrong");
        let lines = ["such x = 1", "bark x + \"a\""];
        assert_eq!(
            uncaught_report(&err, "main.doge", &lines, 2),
            "very error. much broken.\n\n  main.doge:2\n    bark x + \"a\"\n  much wrong"
        );
        assert!(uncaught_report(&err, "main.doge", &lines, 9).contains("main.doge:9\n    \n"));
    }

    #[test]
    fn bonk_error_message_is_the_barked_form() {
        assert_eq!(bonk_error(&Value::int(5)).message, "5");
        assert_eq!(bonk_error(&Value::str("much fail")).message, "much fail");
        assert_eq!(bonk_error(&Value::int(5)).kind, ErrorKind::Bonk);
    }

    #[test]
    fn assert_error_uses_message_or_default() {
        let with_message = assert_error(Some(&Value::str("age much wrong")));
        assert_eq!(with_message.kind, ErrorKind::AssertError);
        assert_eq!(with_message.message, "age much wrong");

        let without = assert_error(None);
        assert_eq!(without.kind, ErrorKind::AssertError);
        assert_eq!(without.message, ASSERT_DEFAULT_MESSAGE);
    }

    #[test]
    fn re_bonking_an_error_preserves_type_and_location() {
        let caught = error_value(&DogeError::key_error("no such key"), "main.doge", 7);
        let re_raised = bonk_error(&caught);
        assert_eq!(re_raised.kind, ErrorKind::KeyError);
        assert_eq!(re_raised.message, "no such key");
        let loc = re_raised
            .location
            .expect("re-raised error keeps its location");
        assert_eq!(&*loc.file, "main.doge");
        assert_eq!(loc.line, 7);
    }

    #[test]
    fn error_value_carries_type_message_and_catch_site() {
        let err = DogeError::type_error("nope");
        match error_value(&err, "script.doge", 3) {
            Value::Error(e) => {
                assert_eq!(e.kind, ErrorKind::TypeError);
                assert_eq!(&*e.message, "nope");
                assert_eq!(&*e.file, "script.doge");
                assert_eq!(e.line, 3);
            }
            other => panic!("expected an Error, got {other:?}"),
        }
    }

    #[test]
    fn error_value_prefers_an_embedded_location_over_the_catch_site() {
        let raised = error_value(&DogeError::overflow("too big"), "raise.doge", 2);
        let re_raised = error_value(&bonk_error(&raised), "catch.doge", 99);
        match re_raised {
            Value::Error(e) => {
                assert_eq!(&*e.file, "raise.doge");
                assert_eq!(e.line, 2);
            }
            other => panic!("expected an Error, got {other:?}"),
        }
    }

    #[test]
    fn error_field_reads_the_four_fields_and_rejects_others() {
        let value = error_value(&DogeError::value_error("bad"), "f.doge", 4);
        let Value::Error(e) = value else {
            panic!("expected an Error");
        };
        assert!(matches!(error_field(&e, "type").unwrap(), Value::Str(s) if &*s == "ValueError"));
        assert!(matches!(error_field(&e, "message").unwrap(), Value::Str(s) if &*s == "bad"));
        assert!(matches!(error_field(&e, "file").unwrap(), Value::Str(s) if &*s == "f.doge"));
        assert!(crate::values_equal(
            &error_field(&e, "line").unwrap(),
            &Value::int(4)
        ));
        assert_eq!(
            error_field(&e, "nope").unwrap_err().kind,
            ErrorKind::AttrError
        );
    }

    #[test]
    fn enter_call_errors_past_limit() {
        let mut depth = 0;
        for _ in 0..RECURSION_LIMIT {
            enter_call(&mut depth).expect("within the limit");
        }
        let err = enter_call(&mut depth).expect_err("one past the limit");
        assert_eq!(err.kind, ErrorKind::RecursionLimit);
        assert_eq!(depth, RECURSION_LIMIT);
    }

    #[test]
    fn exit_call_saturates_at_zero() {
        let mut depth = 0;
        exit_call(&mut depth);
        assert_eq!(depth, 0);
    }

    #[test]
    fn os_problem_drops_the_tag_and_never_shows_rust_wording() {
        let missing = io::Error::from_raw_os_error(2);
        let text = os_problem(&missing);
        assert!(!text.contains("os error"), "{text}");
        assert!(!text.is_empty());
        let custom = io::Error::new(
            io::ErrorKind::InvalidData,
            "stream did not contain valid UTF-8",
        );
        assert_eq!(os_problem(&custom), "the data is not valid UTF-8 text");
    }
}
