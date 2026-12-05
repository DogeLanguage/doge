//! The one path program output takes to stdout. It is buffered: line by line
//! when stdout is a terminal, so an interactive user sees each line as it is
//! printed, and in blocks otherwise, so output to a file or pipe costs one
//! write per block rather than one per line. A block also goes out at the end
//! of a line once a tenth of a second has passed since the last write, and
//! before every blocking wait, so a program killed mid-run loses at most the
//! lines of that last tenth of a second. Every thread shares the buffer, so
//! lines from different pups never interleave mid-line.
//!
//! A reader that goes away (a closed pipe, `doge bark x.doge | head`) ends the
//! program quietly with [`BROKEN_PIPE_STATUS`], the status a shell reports for a
//! program stopped by `SIGPIPE`.

use std::fmt::{self, Write as _};
use std::io::{self, IsTerminal, Write as _};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::error::{DogeError, DogeResult};

/// 128 + `SIGPIPE`.
pub const BROKEN_PIPE_STATUS: i32 = 141;

/// Output not going to a terminal is written once this much has collected.
const BLOCK_BYTES: usize = 64 * 1024;

/// A finished line waits at most this long after the last write.
const FLUSH_AFTER: Duration = Duration::from_millis(100);

struct Buffer {
    text: String,
    line_buffered: Option<bool>,
    written_at: Option<Instant>,
    /// While capturing, output collects here instead of reaching stdout.
    captured: Option<String>,
}

static STDOUT: Mutex<Buffer> = Mutex::new(Buffer {
    text: String::new(),
    line_buffered: None,
    written_at: None,
    captured: None,
});

fn buffer() -> MutexGuard<'static, Buffer> {
    STDOUT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Appends `args` (and a newline when `newline`), then writes the buffer out if
/// a line ended on a terminal or a block filled up.
pub(crate) fn print(args: fmt::Arguments<'_>, newline: bool) -> DogeResult<()> {
    let mut out = buffer();
    let _ = out.text.write_fmt(args);
    if newline {
        out.text.push('\n');
    }
    let line_buffered = *out
        .line_buffered
        .get_or_insert_with(|| io::stdout().is_terminal());
    let due = || out.written_at.is_none_or(|at| at.elapsed() >= FLUSH_AFTER);
    if (newline && (line_buffered || due())) || out.text.len() >= BLOCK_BYTES {
        drain(&mut out)?;
    }
    Ok(())
}

/// Writes out everything printed so far. Called before reading stdin, before an
/// uncaught error is reported, and when a program or REPL step ends.
pub fn flush_stdout() -> DogeResult<()> {
    drain(&mut buffer())
}

/// From now until [`take_captured_stdout`], program output is kept in memory
/// instead of written: `doge test` shows a test's output only when it fails.
pub fn capture_stdout() -> DogeResult<()> {
    let mut out = buffer();
    drain(&mut out)?;
    out.captured = Some(String::new());
    Ok(())
}

/// Everything printed since [`capture_stdout`]; output reaches stdout again.
pub fn take_captured_stdout() -> String {
    let mut out = buffer();
    let mut captured = out.captured.take().unwrap_or_default();
    captured.push_str(&out.text);
    out.text.clear();
    captured
}

/// For the panic hook, which may run while the buffer is held: skips the flush
/// rather than wait.
pub(crate) fn flush_if_free() {
    if let Ok(mut out) = STDOUT.try_lock() {
        let _ = drain(&mut out);
    }
}

fn drain(out: &mut Buffer) -> DogeResult<()> {
    if out.text.is_empty() {
        return Ok(());
    }
    if let Some(captured) = out.captured.as_mut() {
        captured.push_str(&out.text);
        out.text.clear();
        return Ok(());
    }
    let written = {
        let mut stdout = io::stdout().lock();
        stdout
            .write_all(out.text.as_bytes())
            .and_then(|()| stdout.flush())
    };
    out.written_at = Some(Instant::now());
    out.text.clear();
    written.map_err(|err| {
        if err.kind() == io::ErrorKind::BrokenPipe {
            std::process::exit(BROKEN_PIPE_STATUS);
        }
        DogeError::io_error(format!(
            "could not write to stdout: {}",
            crate::error::os_problem(&err)
        ))
    })
}
