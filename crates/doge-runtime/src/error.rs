use std::borrow::Cow;
use std::fmt;
use std::io;
use std::rc::Rc;

use crate::value::{ObjectData, Shared, Value};

/// Past this call depth the runtime raises a catchable
/// [`ErrorKind::RecursionLimit`].
pub const RECURSION_LIMIT: usize = 1000;

/// The stack every thread that runs Doge code gets, so `RECURSION_LIMIT`, not a
/// stack overflow, is what stops runaway recursion.
pub const BIG_STACK_BYTES: usize = 256 * 1024 * 1024;

/// Every runtime error kind, each a built-in class: `Error` is the root, and
/// every other kind inherits from it. A kind's class id is its position here, in
/// every program and on both engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// An instance of `Error` itself, or of a user class inheriting it directly.
    Error,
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
    /// `bonk` of a value that is not an `Error`.
    Bonk,
    AssertError,
    RecursionLimit,
    /// A name read before the line that sets it ran.
    NameError,
}

impl ErrorKind {
    /// Every kind, by class id.
    pub const ALL: [ErrorKind; 13] = [
        ErrorKind::Error,
        ErrorKind::TypeError,
        ErrorKind::DivisionByZero,
        ErrorKind::Overflow,
        ErrorKind::IndexOutOfBounds,
        ErrorKind::KeyError,
        ErrorKind::ValueError,
        ErrorKind::IOError,
        ErrorKind::AttrError,
        ErrorKind::Bonk,
        ErrorKind::AssertError,
        ErrorKind::RecursionLimit,
        ErrorKind::NameError,
    ];

    /// The id of this kind's built-in class.
    pub fn class_id(self) -> u32 {
        self as u32
    }

    /// The kind whose built-in class has id `class_id`.
    pub fn of_class(class_id: u32) -> Option<ErrorKind> {
        ErrorKind::ALL.get(class_id as usize).copied()
    }

    /// The name of this kind's class, which `err.type` of a built-in error reads.
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Error => "Error",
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
/// that does not fail: a fix hint, the call stack, and the `Error` object that
/// was raised, which `oh no` binds as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErrorDetail {
    pub(crate) hint: Option<Cow<'static, str>>,
    pub(crate) trace: Vec<Frame>,
    pub(crate) instance: Option<Instance>,
}

/// An `Error` object travelling with the error it raised. Two are the same when
/// they are the same object.
#[derive(Clone)]
pub struct Instance(pub(crate) Shared<ObjectData>);

impl PartialEq for Instance {
    fn eq(&self, other: &Instance) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Instance {}

impl fmt::Debug for Instance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{}>", self.0.borrow().class_name)
    }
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

    /// The name `err.type` reads: the class of a raised `Error` object, or the
    /// built-in kind's.
    pub fn type_name(&self) -> String {
        match self.instance() {
            Some(instance) => instance.0.borrow().class_name.to_string(),
            None => self.kind.as_str().to_string(),
        }
    }

    pub(crate) fn instance(&self) -> Option<&Instance> {
        self.detail.as_ref()?.instance.as_ref()
    }

    pub(crate) fn with_detail(mut self, detail: ErrorDetail) -> Self {
        self.detail = Some(Box::new(detail));
        self
    }

    pub(crate) fn detail(&self) -> Option<&ErrorDetail> {
        self.detail.as_deref()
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
        if crate::report::warning_waits() {
            crate::report::warn_at_compiled(site);
        }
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

const ASSERT_DEFAULT_MESSAGE: &str = "such amaze. much false.";

/// An object message shows through its `show` hook; a hook that fails raises
/// its own error instead.
pub fn assert_error(
    message: Option<&Value>,
    engine: &mut dyn crate::functions::Engine,
) -> DogeError {
    let text = match message.map(|value| crate::display::display(value, engine)) {
        Some(Ok(text)) => text,
        Some(Err(err)) => return err,
        None => ASSERT_DEFAULT_MESSAGE.to_string(),
    };
    DogeError::new(ErrorKind::AssertError, text)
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
        io::ErrorKind::InvalidInput => "the request does not apply to it",
        io::ErrorKind::Interrupted => "it was interrupted",
        _ => "it failed",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raised_at(err: DogeError, file: u32, line: u32) -> DogeError {
        err.at(site(file, line, 1, line, 2, ""))
    }

    #[test]
    fn assert_error_uses_message_or_default() {
        let with_message = assert_error(
            Some(&Value::str("age much wrong")),
            &mut crate::functions::NoProgram,
        );
        assert_eq!(with_message.kind, ErrorKind::AssertError);
        assert_eq!(with_message.message, "age much wrong");

        let without = assert_error(None, &mut crate::functions::NoProgram);
        assert_eq!(without.kind, ErrorKind::AssertError);
        assert_eq!(without.message, ASSERT_DEFAULT_MESSAGE);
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
        let unknown = io::Error::other("failed to lookup address information");
        assert_eq!(os_problem(&unknown), "it failed");
    }
}
