//! Standard input for `gib` and `env.slurp`: through the REPL's line editor
//! while it owns the terminal, else from stdin itself. Where Ctrl-C stops code
//! instead of ending the process ([`crate::catch_interrupts`]), a read waits on
//! a thread of its own, so an interrupt stops the wait at once.

use std::cell::RefCell;
use std::io::{self, BufRead, Read};
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::error::{DogeError, DogeResult};
use crate::interrupt::{check_interrupt, interrupts_caught, received, start};
use crate::stdlib::not_utf8;

/// Reads one line for `gib`, given its prompt: `Ok(None)` at end of input.
pub type LineReader = Box<dyn FnMut(&str) -> io::Result<Option<String>>>;

thread_local! {
    static LINE_READER: RefCell<Option<LineReader>> = const { RefCell::new(None) };
}

/// Routes `gib` and `env.slurp` on this thread through `reader` (the REPL's
/// line editor, which owns the terminal while a session runs), or back to
/// stdin with `None`. Returns the reader it replaces.
pub fn set_line_reader(reader: Option<LineReader>) -> Option<LineReader> {
    LINE_READER.with(|slot| std::mem::replace(&mut *slot.borrow_mut(), reader))
}

fn with_line_reader<T>(read: impl FnOnce(&mut LineReader) -> T) -> Option<T> {
    LINE_READER.with(|slot| slot.borrow_mut().as_mut().map(read))
}

/// One line, its newline kept, after `prompt` and everything printed so far;
/// `None` at end of input.
pub(crate) fn read_line(prompt: &str) -> DogeResult<io::Result<Option<String>>> {
    crate::stdout::flush_stdout()?;
    if let Some(read) = with_line_reader(|reader| reader(prompt)) {
        return Ok(read);
    }
    show(prompt)?;
    if !interrupts_caught() {
        let mut line = Vec::new();
        return match io::stdin().lock().read_until(b'\n', &mut line) {
            Ok(0) => Ok(Ok(None)),
            Ok(_) => input_text(line).map(|line| Ok(Some(line))),
            Err(err) => Ok(Err(err)),
        };
    }
    waiting().line()
}

/// Input as text. Bytes that are not UTF-8 are a catchable `IOError` naming
/// the first one.
pub(crate) fn input_text(bytes: Vec<u8>) -> DogeResult<String> {
    String::from_utf8(bytes).map_err(|err| {
        DogeError::io_error(format!(
            "could not read input: it is {}",
            not_utf8(err.as_bytes())
        ))
    })
}

fn show(prompt: &str) -> DogeResult<()> {
    if !prompt.is_empty() {
        crate::stdout::print(format_args!("{prompt}"), false)?;
        crate::stdout::flush_stdout()?;
    }
    Ok(())
}

/// Whether reads made while interrupts are caught left input behind: a read
/// an interrupt stopped waiting for, or text read past the line taken. A REPL
/// reads its next entry with [`read_left_line`] then, so its line editor never
/// competes with that read for the terminal.
pub fn input_left() -> bool {
    let waiting = waiting();
    waiting.under_way.is_some() || !waiting.unread.is_empty()
}

/// The next line of the input [`input_left`] found, its newline kept, after
/// `prompt` and everything printed so far, unless an interrupt arrives first;
/// `None` at end of input.
pub fn read_left_line(prompt: &str) -> DogeResult<io::Result<Option<String>>> {
    crate::stdout::flush_stdout()?;
    show(prompt)?;
    waiting().line()
}

/// Everything standard input has left, after everything printed so far.
pub(crate) fn read_all() -> DogeResult<io::Result<Vec<u8>>> {
    crate::stdout::flush_stdout()?;
    let edited = with_line_reader(|reader| {
        let mut text = String::new();
        while let Some(line) = reader("")? {
            text.push_str(&line);
            text.push('\n');
        }
        Ok(text.into_bytes())
    });
    if let Some(read) = edited {
        return Ok(read);
    }
    if !interrupts_caught() {
        let mut bytes = Vec::new();
        return Ok(io::stdin().lock().read_to_end(&mut bytes).map(|_| bytes));
    }
    let mut waiting = waiting();
    while !waiting.at_end {
        if let Err(err) = waiting.fill()? {
            return Ok(Err(err));
        }
    }
    waiting.at_end = false;
    Ok(Ok(std::mem::take(&mut waiting.unread)))
}

/// Standard input as read while interrupts are caught. One lock serves every
/// thread, so the reads of pups never interleave.
struct Waiting {
    /// Read from stdin and left for the next `gib` or `env.slurp`.
    unread: Vec<u8>,
    at_end: bool,
    /// A read an interrupt stopped waiting for: the next one waits for it
    /// instead of starting another, so no input is lost.
    under_way: Option<Receiver<io::Result<Vec<u8>>>>,
}

static WAITING: Mutex<Waiting> = Mutex::new(Waiting {
    unread: Vec::new(),
    at_end: false,
    under_way: None,
});

fn waiting() -> MutexGuard<'static, Waiting> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Waiting {
    fn line(&mut self) -> DogeResult<io::Result<Option<String>>> {
        loop {
            if let Some(line) = self.take_line() {
                return line.map(input_text).transpose().map(Ok);
            }
            if let Err(err) = self.fill()? {
                return Ok(Err(err));
            }
        }
    }

    /// The next whole line, or the last one at end of input; `None` until one
    /// has arrived. The end of input is taken too: on a terminal, input may
    /// follow it.
    fn take_line(&mut self) -> Option<Option<Vec<u8>>> {
        let end = match self.unread.iter().position(|&byte| byte == b'\n') {
            Some(newline) => newline.saturating_add(1),
            None if self.at_end => self.unread.len(),
            None => return None,
        };
        if end == 0 {
            self.at_end = false;
            return Some(None);
        }
        Some(Some(self.unread.drain(..end).collect()))
    }

    /// Waits for more input unless an interrupt arrives first. Input that
    /// arrives with an interrupt stays unread for the next read.
    fn fill(&mut self) -> DogeResult<io::Result<()>> {
        let reading = match self.under_way.take() {
            Some(reading) => reading,
            None => match start(read_some) {
                Ok(reading) => reading,
                Err(err) => return Ok(Err(err)),
            },
        };
        let read = match received(&reading) {
            Ok(read) => read,
            Err(stop) => {
                self.under_way = Some(reading);
                return Err(stop);
            }
        };
        let filled = read.and_then(|read| read).map(|bytes| {
            self.at_end = bytes.is_empty();
            self.unread.extend(bytes);
        });
        check_interrupt()?;
        Ok(filled)
    }
}

/// What one read of stdin returns: a line from a terminal, at most a buffer
/// from a pipe or a file, nothing at end of input.
fn read_some() -> io::Result<Vec<u8>> {
    let mut stdin = io::stdin().lock();
    loop {
        match stdin.fill_buf() {
            Ok(bytes) => {
                let bytes = bytes.to_vec();
                stdin.consume(bytes.len());
                return Ok(bytes);
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
}
