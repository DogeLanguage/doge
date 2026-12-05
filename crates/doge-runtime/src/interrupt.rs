//! Ctrl-C in the REPL. The session asks every piece of Doge code in the
//! process to stop; the interpreter looks at loop back-edges and calls, and
//! the runtime's blocking waits look every [`INTERRUPT_POLL`]. A compiled
//! program never asks: Ctrl-C ends it through the signal, so every wait first
//! writes out what the program printed.

use std::cell::Cell;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::error::{DogeError, DogeResult};

/// The longest a blocking wait sleeps before it looks for an interrupt again.
pub(crate) const INTERRUPT_POLL: Duration = Duration::from_millis(50);

/// How many interrupts the process has been asked for.
static INTERRUPTS: AtomicUsize = AtomicUsize::new(0);

/// Whether Ctrl-C calls [`interrupt`] instead of ending the process.
static CAUGHT: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// How many of [`INTERRUPTS`] this thread has taken.
    static TAKEN: Cell<usize> = const { Cell::new(0) };
}

/// Asks all running Doge code to stop at its next loop iteration, call, or
/// wait. `pls`/`oh no` cannot catch the stop.
pub fn interrupt() {
    INTERRUPTS.fetch_add(1, Ordering::SeqCst);
}

/// Says that Ctrl-C now calls [`interrupt`] instead of ending the process, as
/// in the REPL. A read of standard input then waits on a thread of its own,
/// which an interrupt can stop; otherwise it blocks where it is called.
pub fn catch_interrupts() {
    CAUGHT.store(true, Ordering::SeqCst);
}

pub(crate) fn interrupts_caught() -> bool {
    CAUGHT.load(Ordering::SeqCst)
}

/// Whether an interrupt arrived that this thread has not taken.
pub fn interrupted() -> bool {
    INTERRUPTS.load(Ordering::SeqCst) != TAKEN.with(Cell::get)
}

/// Whether an interrupt arrived since this thread last took one, taking it.
/// Pups keep the interrupt their parent takes, so they stop as well.
pub fn take_interrupt() -> bool {
    let asked = INTERRUPTS.load(Ordering::SeqCst);
    TAKEN.with(|taken| taken.replace(asked) != asked)
}

/// Unwinds interrupted code, and code a trapped `env.exit` is ending. The
/// session that asked for the stop reports it itself; the message shows only
/// when a later snippet fetches a pup the stop ended.
pub fn check_interrupt() -> DogeResult<()> {
    if interrupted() {
        return Err(DogeError::value_error("stopped by ctrl-c"));
    }
    crate::stdlib::env::check_exit()
}

/// Whether running code must unwind past every `pls`: an interrupt, or a
/// trapped `env.exit`.
pub fn stopping() -> bool {
    interrupted() || crate::stdlib::env::exiting()
}

/// What a new pup starts from: an interrupt its parent has not taken stops it.
pub(crate) fn taken() -> usize {
    TAKEN.with(Cell::get)
}

pub(crate) fn inherit(taken: usize) {
    TAKEN.with(|mine| mine.set(taken));
}

/// `None` when the moment is too far away to name, which waits forever.
pub(crate) fn deadline_after(wait: Duration) -> Option<Instant> {
    Instant::now().checked_add(wait)
}

/// How long a blocking wait may sleep next: at most [`INTERRUPT_POLL`], never
/// past `deadline` (`None` waits forever). `Ok(None)` once the deadline has
/// passed, and the interrupt once one is pending.
pub(crate) fn next_wait(deadline: Option<Instant>) -> DogeResult<Option<Duration>> {
    check_interrupt()?;
    crate::stdout::flush_stdout()?;
    let Some(deadline) = deadline else {
        return Ok(Some(INTERRUPT_POLL));
    };
    let left = deadline.saturating_duration_since(Instant::now());
    Ok((!left.is_zero()).then(|| left.min(INTERRUPT_POLL)))
}

/// Sleeps for `wait` unless an interrupt arrives first.
pub(crate) fn rest(wait: Duration) -> DogeResult<()> {
    let deadline = deadline_after(wait);
    while let Some(slice) = next_wait(deadline)? {
        std::thread::sleep(slice);
    }
    Ok(())
}

/// Waits for what `result` carries unless an interrupt arrives first. `None`
/// when the sender is gone without sending: its thread unwound.
pub(crate) fn receive<T>(result: &Receiver<T>) -> DogeResult<Option<T>> {
    loop {
        check_interrupt()?;
        crate::stdout::flush_stdout()?;
        match result.recv_timeout(INTERRUPT_POLL) {
            Ok(value) => return Ok(Some(value)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
        }
    }
}

/// Runs `work` on a thread of its own and waits for it unless an interrupt
/// arrives first, leaving the thread to finish unobserved: for a blocking call
/// nothing can wake, such as resolving a host name. The `io::Error` is a thread
/// the operating system refused to start, or one that unwound.
pub(crate) fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> DogeResult<io::Result<T>> {
    match start(work) {
        Ok(result) => received(&result),
        Err(err) => Ok(Err(err)),
    }
}

/// Starts `work` on a thread of its own, for [`received`] to wait on. The
/// error is a thread the operating system refused to start.
pub(crate) fn start<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> io::Result<Receiver<T>> {
    let (sender, result) = mpsc::sync_channel(1);
    std::thread::Builder::new().spawn(move || {
        let _ = sender.send(work());
    })?;
    Ok(result)
}

/// What the thread [`start`] began returns, unless an interrupt arrives first;
/// the `io::Error` is a thread that unwound.
pub(crate) fn received<T>(result: &Receiver<T>) -> DogeResult<io::Result<T>> {
    Ok(receive(result)?.ok_or_else(|| io::Error::other("it stopped unexpectedly")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_is_sliced_and_ends_at_the_deadline() {
        let far = Instant::now() + Duration::from_secs(60);
        assert_eq!(next_wait(Some(far)).unwrap(), Some(INTERRUPT_POLL));
        assert_eq!(next_wait(None).unwrap(), Some(INTERRUPT_POLL));
        assert_eq!(next_wait(Some(Instant::now())).unwrap(), None);
        let soon = Instant::now() + Duration::from_millis(5);
        assert!(next_wait(Some(soon)).unwrap().unwrap() <= Duration::from_millis(5));
        assert!(deadline_after(Duration::MAX).is_none());
    }
}
