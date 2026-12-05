use std::ops::{Deref, DerefMut};

use crate::token::Span;

pub mod codes;
mod explain;
mod list;
mod render;
mod similar;
#[cfg(test)]
mod tests;

pub use explain::{explain, index_keys};
pub use list::{Diagnostics, ERROR_LIMIT};
pub use similar::best_match;

/// How serious a diagnostic is. An error stops the build; a warning is reported
/// and the build goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

/// One diagnostic kind from the [`codes`] registry: a stable code such as `E0301`
/// that `doge explain` looks up, its severity, and its meme headline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Code {
    pub id: &'static str,
    pub severity: Severity,
    pub headline: &'static str,
}

/// A secondary note on a diagnostic, such as `first defined here`, pointing at
/// another range of the same file.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub span: Span,
    /// The source line `span` starts on, verbatim.
    pub source_line: String,
    pub message: String,
}

/// A machine-applicable fix: replacing `span` (a range of the diagnostic's file)
/// with `replacement` gives the code `message` describes. An editor can offer it
/// as a quick fix; the text form shows the line as it reads after the fix.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub span: Span,
    /// The source line `span` starts on, verbatim.
    pub source_line: String,
    pub replacement: String,
    pub message: String,
}

/// A single compile diagnostic, read through its [`DiagnosticData`] fields. It
/// carries the source lines it points at, so it renders on its own, and a run
/// collects every one it finds into [`Diagnostics`]. Boxed, so a `Result`
/// carrying one stays one pointer wide through the front end's deep recursion.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic(Box<DiagnosticData>);

#[derive(Debug, Clone, PartialEq)]
pub struct DiagnosticData {
    pub code: Code,
    /// Path of the source file, shown in the location line.
    pub path: String,
    /// The offending range; the caret underline spans it.
    pub span: Span,
    /// The source line `span` starts on, verbatim (no trailing newline).
    pub source_line: String,
    /// The precise, plain-language explanation printed after the caret.
    pub message: String,
    /// An optional concrete fix, rendered as `such fix: …`.
    pub hint: Option<String>,
    pub labels: Vec<Label>,
    /// The fix as an edit, when one is unambiguous. Its message is also the hint.
    pub suggestion: Option<Suggestion>,
    /// The input ended inside a construct a later line can still close (an open
    /// bracket, or a string or `{…}` hole on the last line). The REPL keeps
    /// reading instead of reporting it.
    pub incomplete_input: bool,
}

/// Split source into diagnostic lines: one `String` per line, each stripped of a
/// trailing `\r` so caret columns line up on both `\n` and `\r\n` files. Every
/// pass that anchors diagnostics, and every engine that shows the source line of a
/// runtime error, splits its source through this.
pub fn split_source_lines(source: &str) -> Vec<String> {
    source
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect()
}

/// The 1-based source line a diagnostic points at, pulled from a file's
/// already-split lines. A line number past the end falls back to an empty line.
pub(crate) fn source_line(lines: &[String], line: u32) -> String {
    lines
        .get((line as usize).saturating_sub(1))
        .cloned()
        .unwrap_or_default()
}

/// The span of a whole line's content (leading and trailing whitespace left
/// out), for a diagnostic about a line rather than a token, such as a bad
/// `doge.toml` entry. A line past the end is an empty span at the end of input.
pub(crate) fn line_span(source: &str, line: u32) -> Span {
    let mut start = 0;
    for _ in 1..line {
        match source[start..].find('\n') {
            Some(newline) => start += newline + 1,
            None => return Span::end_of(source),
        }
    }
    let text = source[start..].split('\n').next().unwrap_or_default();
    let text = text.strip_suffix('\r').unwrap_or(text);
    let leading = text.len() - text.trim_start().len();
    let content = text.trim();
    let col = text[..leading].chars().count() + 1;
    Span::on_line(
        line,
        col,
        start + leading,
        content.chars().count(),
        content.len(),
    )
}

/// Why a file or directory could not be read, in plain words, and what to do
/// about it. Never the operating system's own text, which differs by platform
/// and locale and carries an `(os error N)` code (root rule 11).
pub(crate) fn io_problem(err: &std::io::Error) -> (&'static str, &'static str) {
    use std::io::ErrorKind;
    match err.kind() {
        ErrorKind::NotFound => ("it does not exist", "check the path"),
        ErrorKind::PermissionDenied => (
            "permission was denied",
            "change its permissions so doge may read it",
        ),
        ErrorKind::IsADirectory => ("it is a directory, not a file", "point at a file"),
        ErrorKind::NotADirectory => (
            "a part of the path is a file, not a directory",
            "fix the path",
        ),
        ErrorKind::InvalidData => ("it is not UTF-8 text", "save it as UTF-8"),
        ErrorKind::ResourceBusy => ("it is busy", "stop whatever is using it, then try again"),
        ErrorKind::OutOfMemory => (
            "there is not enough memory",
            "free some memory, then try again",
        ),
        _ => (
            "the operating system refused",
            "check the path and its permissions, then try again",
        ),
    }
}

pub(crate) fn read_problem(
    path: &std::path::Path,
    err: &std::io::Error,
) -> (&'static str, &'static str) {
    if path.is_dir() {
        return io_problem(&std::io::Error::from(std::io::ErrorKind::IsADirectory));
    }
    io_problem(err)
}

/// How many arguments a callee accepts, as every arity message phrases it: `2 arguments`
/// when exact, `1 or 2 arguments` when one is optional, `1 to 3 arguments` for a wider
/// range, and `at least 1 argument` when a variadic leaves it unbounded. The runtime's
/// arity errors use the same wording (guard `arity_wording_parity`).
pub fn arity_phrase(min: usize, max: Option<usize>) -> String {
    let noun = |count: usize| if count == 1 { "argument" } else { "arguments" };
    match max {
        Some(max) if max == min => format!("{min} {}", noun(min)),
        Some(max) if max == min + 1 => format!("{min} or {max} arguments"),
        Some(max) => format!("{min} to {max} arguments"),
        None => format!("at least {min} {}", noun(min)),
    }
}

impl Diagnostic {
    pub fn new(
        code: Code,
        path: impl Into<String>,
        span: Span,
        source_line: impl Into<String>,
        message: impl Into<String>,
    ) -> Diagnostic {
        Diagnostic(Box::new(DiagnosticData {
            code,
            path: path.into(),
            span,
            source_line: source_line.into(),
            message: message.into(),
            hint: None,
            labels: Vec::new(),
            suggestion: None,
            incomplete_input: false,
        }))
    }

    /// Build a diagnostic against a file's already-split `lines`.
    pub(crate) fn at(
        code: Code,
        path: &str,
        lines: &[String],
        span: Span,
        message: impl Into<String>,
    ) -> Diagnostic {
        Diagnostic::new(code, path, span, source_line(lines, span.line), message)
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Diagnostic {
        self.hint = Some(hint.into());
        self
    }

    /// Add a secondary note at `span`, a range of the same file as the diagnostic.
    pub(crate) fn with_label(
        mut self,
        lines: &[String],
        span: Span,
        message: impl Into<String>,
    ) -> Diagnostic {
        self.labels.push(Label {
            span,
            source_line: source_line(lines, span.line),
            message: message.into(),
        });
        self
    }

    /// Attach the fix that replaces `span` (a range of the same file) with
    /// `replacement`; `message` becomes the hint.
    pub(crate) fn with_suggestion(
        mut self,
        lines: &[String],
        span: Span,
        replacement: impl Into<String>,
        message: impl Into<String>,
    ) -> Diagnostic {
        let message = message.into();
        self.hint = Some(message.clone());
        self.suggestion = Some(Suggestion {
            span,
            source_line: source_line(lines, span.line),
            replacement: replacement.into(),
            message,
        });
        self
    }

    pub(crate) fn at_end_of_input(mut self) -> Diagnostic {
        self.incomplete_input = true;
        self
    }

    pub fn headline(&self) -> &'static str {
        self.code.headline
    }

    pub fn severity(&self) -> Severity {
        self.code.severity
    }
}

impl Deref for Diagnostic {
    type Target = DiagnosticData;

    fn deref(&self) -> &DiagnosticData {
        &self.0
    }
}

impl DerefMut for Diagnostic {
    fn deref_mut(&mut self) -> &mut DiagnosticData {
        &mut self.0
    }
}
