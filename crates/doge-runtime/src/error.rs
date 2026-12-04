use std::borrow::Cow;
use std::fmt;
use std::io;
use std::rc::Rc;

use crate::report::SourceMap;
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
    /// A name read before the line that sets it ran.
    NameError,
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
            ErrorKind::NameError => "NameError",
        }
    }
}

/// One step of an error's call stack: a source range in a program file and the
/// function it is in. A trace starts where the error was raised; each later
/// frame is the call that led there, innermost first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// The program file, by its file id (`0` is the entry).
    pub file: u32,
    pub line: u32,
    /// 1-based, counting characters.
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    /// The function the range is in, such as `Shibe.speak` for a method; empty
    /// at a file's top level.
    pub func: Cow<'static, str>,
}

/// A [`Frame`] fixed at compile time: one entry of a generated program's site
/// table.
pub const fn site(
    file: u32,
    line: u32,
    col: u32,
    end_line: u32,
    end_col: u32,
    func: &'static str,
) -> Frame {
    Frame {
        file,
        line,
        col,
        end_line,
        end_col,
        func: Cow::Borrowed(func),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DogeError {
    pub kind: ErrorKind,
    pub message: String,
    detail: Option<Box<ErrorDetail>>,
}

/// What only some errors carry, boxed so a `DogeResult` stays small on the path
/// that does not fail: a fix hint and the call stack.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErrorDetail {
    hint: Option<Cow<'static, str>>,
    trace: Vec<Frame>,
}

impl DogeError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        DogeError {
            kind,
            message: message.into(),
            detail: None,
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

    /// The concrete fix an uncaught report shows as `such fix: …`.
    pub fn with_hint(mut self, hint: impl Into<Cow<'static, str>>) -> Self {
        self.detail.get_or_insert_with(Box::default).hint = Some(hint.into());
        self
    }

    pub fn hint(&self) -> Option<&str> {
        self.detail.as_ref()?.hint.as_deref()
    }

    /// Where the error was raised, then each call that led there.
    pub fn trace(&self) -> &[Frame] {
        self.detail.as_ref().map_or(&[], |detail| &detail.trace)
    }

    /// Records the next frame outward: the raise site first, then each call the
    /// error leaves through.
    #[cold]
    #[inline(never)]
    pub fn at(mut self, frame: Frame) -> Self {
        self.detail
            .get_or_insert_with(Box::default)
            .trace
            .push(frame);
        self
    }
}

/// Locates a generated program's failed call at its site.
pub trait AtSite {
    fn at(self, site: &Frame) -> Self;
}

impl<T> AtSite for DogeResult<T> {
    #[inline(always)]
    fn at(self, site: &Frame) -> Self {
        match self {
            Ok(value) => Ok(value),
            Err(err) => Err(err.at(site.clone())),
        }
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
    /// Kept for `bonk err`, which re-raises with the original hint and stack.
    pub(crate) detail: Option<Box<ErrorDetail>>,
}

/// `bonk err` re-raises a caught `Error` with its type, message, hint, and
/// original stack, to which the `bonk` adds its own site; any other value raises
/// a `Bonk` whose message is what `bark` would print.
pub fn bonk_error(value: &Value) -> DogeError {
    match value {
        Value::Error(e) => DogeError {
            kind: e.kind,
            message: e.message.to_string(),
            detail: e.detail.clone(),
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

/// The value bound by `oh no err!`: its `file` and `line` are where the error
/// was raised, the first frame of its trace.
pub fn error_value<S: SourceMap + ?Sized>(err: &DogeError, sources: &S) -> Value {
    let (file, line) = match err.trace().first() {
        Some(frame) => (Rc::from(sources.path(frame.file)), frame.line),
        None => (Rc::from(""), 0),
    };
    Value::Error(Rc::new(ErrorData {
        kind: err.kind,
        message: Rc::from(err.message.as_str()),
        file,
        line,
        detail: err.detail.clone(),
    }))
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

const RECURSION_HINT: &str =
    "make sure every recursive call moves toward a case that returns without recursing, or use a loop";

/// Pairs with [`exit_call`].
pub fn enter_call(depth: &mut usize) -> DogeResult<()> {
    if *depth >= RECURSION_LIMIT {
        return Err(DogeError::new(
            ErrorKind::RecursionLimit,
            format!("too much recursion: more than {RECURSION_LIMIT} calls deep"),
        )
        .with_hint(RECURSION_HINT));
    }
    *depth = depth.saturating_add(1);
    Ok(())
}

pub fn exit_call(depth: &mut usize) {
    *depth = depth.saturating_sub(1);
}

pub type DogeResult<T = crate::Value> = Result<T, DogeError>;

/// What went wrong in an I/O error, in words a Doge user can act on: the
/// operating system's own text without its `(os error N)` tag, or a plain phrase
/// for the errors Rust itself raises, whose wording names Rust's types.
pub fn os_problem(err: &io::Error) -> String {
    if err.raw_os_error().is_some() {
        let text = err.to_string();
        return text
            .rsplit_once(" (os error ")
            .map(|(problem, _)| problem.to_string())
            .unwrap_or(text);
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

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCES: &[(&str, &[&str])] = &[("main.doge", &[]), ("raise.doge", &[])];

    fn raised_at(err: DogeError, file: u32, line: u32) -> DogeError {
        err.at(site(file, line, 1, line, 2, ""))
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
    fn re_bonking_an_error_keeps_its_type_hint_and_stack() {
        let raised = raised_at(DogeError::key_error("no such key").with_hint("look"), 0, 7);
        let caught = error_value(&raised, SOURCES);
        let re_raised = bonk_error(&caught);
        assert_eq!(re_raised.kind, ErrorKind::KeyError);
        assert_eq!(re_raised.message, "no such key");
        assert_eq!(re_raised.hint(), Some("look"));
        assert_eq!(re_raised.trace(), raised.trace());
    }

    #[test]
    fn error_value_reads_file_and_line_from_the_raise_site() {
        let raised = raised_at(DogeError::type_error("nope"), 1, 2);
        match error_value(&raised.at(site(0, 9, 1, 9, 2, "")), SOURCES) {
            Value::Error(e) => {
                assert_eq!(e.kind, ErrorKind::TypeError);
                assert_eq!(&*e.message, "nope");
                assert_eq!(&*e.file, "raise.doge");
                assert_eq!(e.line, 2);
            }
            other => panic!("expected an Error, got {other:?}"),
        }
    }

    #[test]
    fn a_trace_grows_outward_and_a_fresh_error_has_none() {
        let fresh = DogeError::overflow("too big");
        assert!(fresh.trace().is_empty());
        assert_eq!(fresh.hint(), None);
        let traced = raised_at(fresh, 0, 3).at(site(0, 8, 1, 8, 4, "f"));
        let lines: Vec<u32> = traced.trace().iter().map(|frame| frame.line).collect();
        assert_eq!(lines, [3, 8]);
        let located: DogeResult<()> = Err(DogeError::overflow("x"));
        assert_eq!(
            located.at(&site(0, 4, 2, 4, 5, "")).unwrap_err().trace()[0].col,
            2
        );
    }

    #[test]
    fn error_field_reads_the_four_fields_and_rejects_others() {
        let value = error_value(&raised_at(DogeError::value_error("bad"), 1, 4), SOURCES);
        let Value::Error(e) = value else {
            panic!("expected an Error");
        };
        assert!(matches!(error_field(&e, "type").unwrap(), Value::Str(s) if &*s == "ValueError"));
        assert!(matches!(error_field(&e, "message").unwrap(), Value::Str(s) if &*s == "bad"));
        assert!(matches!(error_field(&e, "file").unwrap(), Value::Str(s) if &*s == "raise.doge"));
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
        assert_eq!(err.hint(), Some(RECURSION_HINT));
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
