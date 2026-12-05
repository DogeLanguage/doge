//! The report of an uncaught runtime error, the same bytes from both engines: the
//! error type, the failing expression under a caret with the message, the calls
//! that led there (most recent first), and the fix hint.

use std::cell::Cell;
use std::fmt::Write as _;
use std::io::IsTerminal;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

use unicode_width::UnicodeWidthChar;

use crate::color::use_color;
use crate::error::{DogeError, DogeResult, Frame};

const UNCAUGHT_HEADLINE: &str = "very error. much broken.";
pub const DEPRECATED_HEADLINE: &str = "very old. much deprecated.";
const EARLY_EXIT_HEADLINE: &str = "very exit. much early.";

/// A tab in a shown source line prints as this many spaces, so the caret below
/// it lines up whatever the terminal's tab stops are.
const TAB_SPACES: &str = "    ";

/// A longer stack shows this many of its innermost calls and of its outermost,
/// and counts the calls between.
const SHOWN_INNER_CALLS: usize = 10;
const SHOWN_OUTER_CALLS: usize = 3;

const RED: &str = "\x1b[1;31m";
const BLUE: &str = "\x1b[1;34m";
const GREEN: &str = "\x1b[1;32m";
const YELLOW: &str = "\x1b[1;33m";
const RESET: &str = "\x1b[0m";

/// Where a report reads each program file's path and source lines, by file id.
pub trait SourceMap {
    fn path(&self, file: u32) -> &str;
    /// The 1-based `line` of `file`, empty past its end.
    fn line(&self, file: u32, line: u32) -> &str;
}

/// A compiled program's embedded table: `(path, lines)` per file id.
impl SourceMap for [(&str, &[&str])] {
    fn path(&self, file: u32) -> &str {
        self.get(file as usize).map_or("", |(path, _)| path)
    }

    fn line(&self, file: u32, line: u32) -> &str {
        self.get(file as usize)
            .and_then(|(_, lines)| lines.get((line as usize).wrapping_sub(1)))
            .copied()
            .unwrap_or("")
    }
}

/// The sources an interpreter session reports against, registered per file id:
/// a loaded program's files, or a REPL snippet.
#[derive(Debug, Default)]
pub struct SourceTable {
    files: Vec<(String, Vec<String>)>,
}

impl SourceTable {
    /// `lines` split as the compiler splits a file (`split_source_lines`), so the
    /// engines show the same text.
    pub fn set(&mut self, file: u32, path: &str, lines: Vec<String>) {
        if let Some(slot) = self.slot(file) {
            *slot = (path.to_string(), lines);
        }
    }

    /// Renames `file`, keeping its lines.
    pub fn set_path(&mut self, file: u32, path: &str) {
        if let Some(slot) = self.slot(file) {
            slot.0 = path.to_string();
        }
    }

    /// `None` only for a file number past the address space.
    fn slot(&mut self, file: u32) -> Option<&mut (String, Vec<String>)> {
        let at = usize::try_from(file).ok()?;
        if self.files.len() <= at {
            self.files.resize_with(at.checked_add(1)?, Default::default);
        }
        self.files.get_mut(at)
    }
}

impl SourceMap for SourceTable {
    fn path(&self, file: u32) -> &str {
        self.files.get(file as usize).map_or("", |(path, _)| path)
    }

    fn line(&self, file: u32, line: u32) -> &str {
        self.files
            .get(file as usize)
            .and_then(|(_, lines)| lines.get((line as usize).wrapping_sub(1)))
            .map_or("", String::as_str)
    }
}

/// Ends a program: writes out its buffered output, then reports an uncaught
/// error (or a failure to write that output) on stderr, coloured as
/// [`use_color`] decides.
pub fn finish_run<S: SourceMap + ?Sized>(result: DogeResult<()>, sources: &S) -> ExitCode {
    finish_run_with_color(result, sources, use_color(std::io::stderr().is_terminal()))
}

/// [`finish_run`] with the colour decided by the caller, such as `doge --color`.
pub fn finish_run_with_color<S: SourceMap + ?Sized>(
    result: DogeResult<()>,
    sources: &S,
    color: bool,
) -> ExitCode {
    finish_run_to(result, sources, color, &mut std::io::stderr())
}

/// A report `stderr` refuses (closed, or a pipe nobody reads) is dropped: there
/// is nowhere left to say so, and the exit status still tells.
fn finish_run_to<S: SourceMap + ?Sized>(
    result: DogeResult<()>,
    sources: &S,
    color: bool,
    stderr: &mut impl std::io::Write,
) -> ExitCode {
    warn_unlocated();
    match result.and_then(|()| crate::stdout::flush_stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = crate::stdout::flush_stdout();
            let _ = stderr.write_all(uncaught_report(&err, sources, color).as_bytes());
            ExitCode::FAILURE
        }
    }
}

/// The report as text, ANSI-coloured when `color` is set:
///
/// ```text
/// very error. much broken. (DivisionByZero)
///
///   helper.doge:2:12 in boom
///   2 |     return x // 0
///     |            ^^^^^^ cannot // by zero
///
///   from main.doge:4:6
///   4 | bark helper.boom(3)
///     |      --------------
/// ```
pub fn uncaught_report<S: SourceMap + ?Sized>(err: &DogeError, sources: &S, color: bool) -> String {
    let headline = format!("{UNCAUGHT_HEADLINE} ({})", err.type_name());
    report(&headline, err, sources, color)
}

/// What `doge test` shows for a test that called `env.exit`: where the call
/// was, under its own headline, since no error was raised.
pub fn early_exit_report<S: SourceMap + ?Sized>(
    err: &DogeError,
    sources: &S,
    color: bool,
) -> String {
    report(EARLY_EXIT_HEADLINE, err, sources, color)
}

fn report<S: SourceMap + ?Sized>(
    headline: &str,
    err: &DogeError,
    sources: &S,
    color: bool,
) -> String {
    let painter = Painter { color };
    let mut out = painter.paint(RED, headline);
    out.push_str("\n\n");
    match err.trace().split_first() {
        None => {
            let _ = writeln!(out, "  {}", err.message);
        }
        Some((raised, callers)) => {
            let mark = Mark {
                frame: raised,
                symbol: "^",
                style: RED,
                message: Some(&err.message),
            };
            painter.frame(&mut out, sources, "", &mark);
            if !callers.is_empty() {
                out.push('\n');
            }
            for entry in stack_entries(callers) {
                match entry {
                    Entry::Call(frame) => {
                        let mark = Mark {
                            frame,
                            symbol: "-",
                            style: BLUE,
                            message: None,
                        };
                        painter.frame(&mut out, sources, "from ", &mark);
                    }
                    Entry::Repeated(times) => {
                        let _ = writeln!(
                            out,
                            "  [the call above repeated {times} more {}]",
                            plural(times, "time")
                        );
                    }
                    Entry::Hidden(calls) => {
                        let _ = writeln!(out, "  [... {calls} more {} ...]", plural(calls, "call"));
                    }
                }
            }
        }
    }
    if let Some(hint) = err.hint() {
        let _ = writeln!(out, "\n{} {hint}", painter.paint(GREEN, "such fix:"));
    }
    out
}

/// A runtime deprecation: a call that still works but is going away. Its `code`
/// is registered in the compiler's code table and explained in the error index.
pub struct Deprecation {
    pub code: &'static str,
    pub message: &'static str,
    pub fix: &'static str,
}

/// How many warnings wait, across threads, for the call site that raised them.
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// A compiled program's sources, for locating a warning while it runs.
static PROGRAM_FILES: OnceLock<CompiledFiles> = OnceLock::new();

type CompiledFiles = &'static [(&'static str, &'static [&'static str])];

thread_local! {
    static WAITING_HERE: Cell<Option<&'static Deprecation>> = const { Cell::new(None) };
}

/// Notes `what` the first time it is used in a run. Only the running program
/// sees which method a call reaches, and the method does not know where it was
/// called from, so the warning waits for the call's site: the next
/// [`warn_at`] on this thread prints it, after anything already printed.
pub fn warn_deprecated(what: &'static Deprecation) {
    static WARNED: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let first = match WARNED.lock() {
        Ok(mut warned) if !warned.contains(&what.code) => {
            warned.push(what.code);
            true
        }
        _ => false,
    };
    if first {
        if let Some(earlier) = WAITING_HERE.replace(Some(what)) {
            print_warning(earlier, None::<(&Frame, &SourceTable)>);
        } else {
            WAITING.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// Whether some thread holds a warning that waits for its call site: the
/// cheap check every located call makes before [`warn_at`].
#[inline(always)]
pub fn warning_waits() -> bool {
    WAITING.load(Ordering::Relaxed) != 0
}

/// Prints the warning this thread raised during the call at `site`, if any.
#[cold]
#[inline(never)]
pub fn warn_at<S: SourceMap + ?Sized>(site: &Frame, sources: &S) {
    if let Some(what) = take_waiting() {
        print_warning(what, Some((site, sources)));
    }
}

/// [`warn_at`] for a compiled program, against the sources [`run_main`]
/// registered.
///
/// [`run_main`]: crate::run_main
#[cold]
#[inline(never)]
pub(crate) fn warn_at_compiled(site: &Frame) {
    match PROGRAM_FILES.get() {
        Some(files) => warn_at(site, *files),
        None => warn_unlocated(),
    }
}

pub(crate) fn register_program_files(files: CompiledFiles) {
    let _ = PROGRAM_FILES.set(files);
}

/// Prints a warning no call site took, when the run ends.
fn warn_unlocated() {
    if let Some(what) = take_waiting() {
        print_warning(what, None::<(&Frame, &SourceTable)>);
    }
}

fn take_waiting() -> Option<&'static Deprecation> {
    let what = WAITING_HERE.take()?;
    WAITING.fetch_sub(1, Ordering::SeqCst);
    Some(what)
}

fn print_warning<S: SourceMap + ?Sized>(what: &Deprecation, site: Option<(&Frame, &S)>) {
    let _ = crate::stdout::flush_stdout();
    let color = use_color(std::io::stderr().is_terminal());
    let _ = std::io::Write::write_all(
        &mut std::io::stderr(),
        deprecation_report(what, site, color).as_bytes(),
    );
}

fn deprecation_report<S: SourceMap + ?Sized>(
    what: &Deprecation,
    site: Option<(&Frame, &S)>,
    color: bool,
) -> String {
    let painter = Painter { color };
    let headline = format!("{DEPRECATED_HEADLINE} (warning {})", what.code);
    let mut out = painter.paint(YELLOW, &headline);
    out.push_str("\n\n");
    match site {
        Some((frame, sources)) => {
            let mark = Mark {
                frame,
                symbol: "^",
                style: YELLOW,
                message: Some(what.message),
            };
            painter.frame(&mut out, sources, "", &mark);
        }
        None => {
            let _ = writeln!(out, "  {}", what.message);
        }
    }
    let _ = writeln!(out, "\n{} {}", painter.paint(GREEN, "such fix:"), what.fix);
    out
}

fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        noun.to_string()
    } else {
        format!("{noun}s")
    }
}

/// One shown frame: its range underlined with `symbol` in `style`, and the
/// error's message after the raise site's underline.
struct Mark<'a> {
    frame: &'a Frame,
    symbol: &'static str,
    style: &'static str,
    message: Option<&'a str>,
}

struct Painter {
    color: bool,
}

impl Painter {
    fn paint(&self, style: &str, text: &str) -> String {
        if self.color {
            format!("{style}{text}{RESET}")
        } else {
            text.to_string()
        }
    }

    fn frame<S: SourceMap + ?Sized>(&self, out: &mut String, sources: &S, lead: &str, mark: &Mark) {
        let frame = mark.frame;
        let _ = write!(
            out,
            "  {lead}{}:{}:{}",
            sources.path(frame.file),
            frame.line,
            frame.col
        );
        if !frame.func.is_empty() {
            let _ = write!(out, " in {}", frame.func);
        }
        out.push('\n');
        let source = sources.line(frame.file, frame.line);
        let gutter = frame.line.to_string().len();
        let shown = format!("  {} | {}", frame.line, source.replace('\t', TAB_SPACES));
        out.push_str(shown.trim_end());
        out.push('\n');
        let (pad, width) = underline(source, frame);
        let marked = match mark.message {
            Some(message) => format!("{} {message}", mark.symbol.repeat(width)),
            None => mark.symbol.repeat(width),
        };
        let _ = writeln!(
            out,
            "  {:gutter$} | {}{}",
            "",
            " ".repeat(pad),
            self.paint(mark.style, &marked)
        );
    }
}

/// The display columns before `frame`'s range on its line and the width of its
/// underline: at least one column, and only to the end of the line when the
/// range runs on. Wide characters count two columns and a tab counts four.
fn underline(source: &str, frame: &Frame) -> (usize, usize) {
    let first = frame.col.saturating_sub(1) as usize;
    let end = if frame.end_line == frame.line {
        (frame.end_col.saturating_sub(1) as usize).max(first)
    } else {
        usize::MAX
    };
    let (mut pad, mut width) = (0usize, 0usize);
    for (at, c) in source.chars().enumerate() {
        let columns = match c {
            '\t' => TAB_SPACES.len(),
            c => c.width().unwrap_or(0),
        };
        if at < first {
            pad = pad.saturating_add(columns);
        } else if at < end {
            width = width.saturating_add(columns);
        }
    }
    (pad, width.max(1))
}

enum Entry<'a> {
    Call(&'a Frame),
    /// The call before it, made this many more times in a row: recursion.
    Repeated(usize),
    /// Calls left out of a long stack.
    Hidden(usize),
}

/// The calls a report shows, innermost first: a run of identical calls collapses
/// to one and a count, and past `SHOWN_INNER_CALLS + SHOWN_OUTER_CALLS` runs the
/// middle ones are counted instead of shown.
fn stack_entries(callers: &[Frame]) -> Vec<Entry<'_>> {
    let mut runs: Vec<(&Frame, usize)> = Vec::new();
    for frame in callers {
        match runs.last_mut() {
            Some((last, count)) if *last == frame => *count = count.saturating_add(1),
            _ => runs.push((frame, 1)),
        }
    }
    let hidden = runs
        .len()
        .saturating_sub(SHOWN_INNER_CALLS + SHOWN_OUTER_CALLS);
    let mut entries = Vec::new();
    let mut runs = runs.into_iter();
    for (frame, count) in runs.by_ref().take(SHOWN_INNER_CALLS) {
        push_run(&mut entries, frame, count);
    }
    if hidden > 0 {
        let calls = runs.by_ref().take(hidden).map(|(_, count)| count).sum();
        entries.push(Entry::Hidden(calls));
    }
    for (frame, count) in runs {
        push_run(&mut entries, frame, count);
    }
    entries
}

fn push_run<'a>(entries: &mut Vec<Entry<'a>>, frame: &'a Frame, count: usize) {
    entries.push(Entry::Call(frame));
    if let Some(more) = count.checked_sub(1).filter(|&more| more > 0) {
        entries.push(Entry::Repeated(more));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::site;

    const MAIN: &[&str] = &["such f much x:", "    return x // 0", "wow", "bark f(3)"];
    const SOURCES: &[(&str, &[&str])] = &[("main.doge", MAIN)];

    #[test]
    fn a_report_stderr_refuses_still_fails_the_run_without_a_panic() {
        struct BrokenPipe;
        impl std::io::Write for BrokenPipe {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        let err = Err(DogeError::value_error("much wrong"));
        let code = finish_run_to(err, SOURCES, false, &mut BrokenPipe);
        assert_eq!(code, ExitCode::FAILURE);
    }

    fn report(err: &DogeError) -> String {
        uncaught_report(err, SOURCES, false)
    }

    #[test]
    fn a_report_names_the_type_points_at_the_range_and_lists_the_calls() {
        let err = DogeError::division_by_zero("cannot // by zero")
            .with_hint("check the divisor first")
            .at(site(0, 2, 12, 2, 18, "f"))
            .at(site(0, 4, 6, 4, 10, ""));
        assert_eq!(
            report(&err),
            "very error. much broken. (DivisionByZero)\n\n  \
             main.doge:2:12 in f\n  2 |     return x // 0\n    |            ^^^^^^ cannot // by zero\n\n  \
             from main.doge:4:6\n  4 | bark f(3)\n    |      ----\n\n\
             such fix: check the divisor first\n"
        );
    }

    #[test]
    fn an_error_with_no_site_shows_its_message() {
        let err = DogeError::io_error("the connection was cut off");
        assert_eq!(
            report(&err),
            "very error. much broken. (IOError)\n\n  the connection was cut off\n"
        );
    }

    #[test]
    fn recursion_collapses_and_a_long_stack_is_cut_in_the_middle() {
        let mut err = DogeError::new(crate::ErrorKind::RecursionLimit, "deep");
        for _ in 0..1000 {
            err = err.at(site(0, 2, 12, 2, 16, "f"));
        }
        let text = report(&err.at(site(0, 4, 6, 4, 10, "")));
        assert_eq!(text.matches("\n  from ").count(), 2, "{text}");
        assert!(
            text.contains("  [the call above repeated 998 more times]\n"),
            "{text}"
        );

        let mut err = DogeError::type_error("x");
        for line in 1..=20 {
            err = err.at(site(0, line, 1, line, 2, "f"));
        }
        let text = report(&err);
        assert_eq!(text.matches("\n  from ").count(), 13, "{text}");
        assert!(text.contains("  [... 6 more calls ...]\n"), "{text}");
    }

    #[test]
    fn colour_marks_the_headline_the_carets_and_the_hint() {
        let err = DogeError::type_error("bad")
            .with_hint("fix")
            .at(site(0, 4, 1, 4, 5, ""));
        let text = uncaught_report(&err, SOURCES, true);
        assert!(text.starts_with(&format!("{RED}very error.")), "{text:?}");
        assert!(text.contains(&format!("{RED}^^^^ bad{RESET}")), "{text:?}");
        assert!(
            text.contains(&format!("{GREEN}such fix:{RESET}")),
            "{text:?}"
        );
    }

    #[test]
    fn the_underline_counts_display_columns() {
        let frame = |col, end_col| site(0, 1, col, 1, end_col, "");
        assert_eq!(underline("bark \"🐶🐶\" + nope", &frame(13, 17)), (14, 4));
        assert_eq!(underline("\tx", &frame(2, 3)), (4, 1));
        assert_eq!(underline("wow", &frame(4, 4)), (3, 1));
        let mut runaway = frame(2, 3);
        runaway.end_line = 3;
        assert_eq!(underline("f(a,", &runaway), (1, 3));
    }

    #[test]
    fn a_deprecation_names_its_code_the_call_the_change_and_the_fix() {
        let what = Deprecation {
            code: "W0801",
            message: "Dict.remove is deprecated",
            fix: "write d.pop(key)",
        };
        let call = site(0, 4, 6, 4, 10, "");
        assert_eq!(
            deprecation_report(&what, Some((&call, SOURCES)), false),
            "very old. much deprecated. (warning W0801)\n\n  main.doge:4:6\n  4 | bark f(3)\n    |      ^^^^ Dict.remove is deprecated\n\nsuch fix: write d.pop(key)\n"
        );
        let unlocated = deprecation_report(&what, None::<(&Frame, &SourceTable)>, false);
        assert_eq!(
            unlocated,
            "very old. much deprecated. (warning W0801)\n\n  Dict.remove is deprecated\n\nsuch fix: write d.pop(key)\n"
        );
        assert!(deprecation_report(&what, Some((&call, SOURCES)), true).starts_with(YELLOW));
    }
    #[test]
    fn sources_answer_empty_past_their_end() {
        let mut table = SourceTable::default();
        table.set(2, "m.doge", vec!["x".to_string()]);
        table.set_path(2, "n.doge");
        assert_eq!(
            (table.path(2), table.line(2, 1), table.line(2, 2)),
            ("n.doge", "x", "")
        );
        assert_eq!((table.path(0), table.line(9, 1)), ("", ""));
        assert_eq!((SOURCES.path(5), SOURCES.line(0, 0)), ("", ""));
    }
}
