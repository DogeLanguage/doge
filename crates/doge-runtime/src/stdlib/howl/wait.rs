//! Blocking socket calls in slices of the wait, so a timeout or an interrupt
//! ends them: the standard library has no timed accept, and a read or write
//! with no timeout would otherwise block until the peer acts.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use super::seconds_text;
use crate::error::{os_problem, DogeError, DogeResult};
use crate::interrupt::{deadline_after, next_wait};

/// The longest pause between checks for a client.
const ACCEPT_POLL: Duration = Duration::from_millis(10);

/// The standard library has no timed accept, so the listener turns
/// non-blocking and is checked with short pauses until a client arrives, the
/// deadline passes, or an interrupt arrives; both the listener and the new
/// connection end up blocking again.
pub(super) fn accept_until(
    listener: &TcpListener,
    deadline: Option<Instant>,
) -> DogeResult<io::Result<(TcpStream, SocketAddr)>> {
    if let Err(err) = listener.set_nonblocking(true) {
        return Ok(Err(err));
    }
    let polled = poll_accept(listener, deadline);
    let restored = listener.set_nonblocking(false);
    Ok(polled?.and_then(|(stream, addr)| {
        restored?;
        stream.set_nonblocking(false)?;
        Ok((stream, addr))
    }))
}

fn poll_accept(
    listener: &TcpListener,
    deadline: Option<Instant>,
) -> DogeResult<io::Result<(TcpStream, SocketAddr)>> {
    loop {
        match listener.accept() {
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => match next_wait(deadline)? {
                Some(slice) => std::thread::sleep(ACCEPT_POLL.min(slice)),
                None => return Ok(Err(io::Error::from(io::ErrorKind::TimedOut))),
            },
            other => return Ok(other),
        }
    }
}

/// Writes in slices of the wait, so an interrupt stops a send the peer is not
/// reading.
pub(super) fn write_sliced(stream: &mut TcpStream, mut rest: &[u8]) -> DogeResult<io::Result<()>> {
    let mut slice_set = None;
    while !rest.is_empty() {
        let wrote = sliced(None, |slice| {
            if slice_set != Some(slice) {
                stream.set_write_timeout(Some(slice))?;
                slice_set = Some(slice);
            }
            stream.write(rest)
        })?;
        match wrote {
            Some(Ok(0)) | None => return Ok(Err(io::Error::from(io::ErrorKind::WriteZero))),
            Some(Ok(sent)) => rest = rest.get(sent..).unwrap_or_default(),
            Some(Err(err)) => return Ok(Err(err)),
        }
    }
    Ok(Ok(()))
}

/// Runs `attempt` with a slice of the wait until it does anything but run out
/// of its slice: `None` once `deadline` passes, the interrupt once one arrives.
fn sliced<T>(
    deadline: Option<Instant>,
    mut attempt: impl FnMut(Duration) -> io::Result<T>,
) -> DogeResult<Option<io::Result<T>>> {
    while let Some(slice) = next_wait(deadline)? {
        match attempt(slice) {
            Err(err) if slice_ran_out(&err) || err.kind() == io::ErrorKind::Interrupted => {}
            done => return Ok(Some(done)),
        }
    }
    Ok(None)
}

/// An expired socket timeout surfaces as `WouldBlock` on Unix and `TimedOut` on
/// Windows; a `TimedOut` on Unix is the kernel's own, and stays an error.
fn slice_ran_out(err: &io::Error) -> bool {
    match err.kind() {
        io::ErrorKind::WouldBlock => true,
        io::ErrorKind::TimedOut => cfg!(windows),
        _ => false,
    }
}

/// Reads in slices of the wait, so an interrupt stops it; the script's own
/// `set_timeout` stays on the socket and bounds the whole read. The bytes read
/// are the front of `chunk`; none means end of input.
pub(super) fn read_some<'a>(
    fname: &str,
    stream: &mut TcpStream,
    chunk: &'a mut [u8],
) -> DogeResult<&'a [u8]> {
    let timeout = stream.read_timeout().ok().flatten();
    let mut slice_set = None;
    let read = sliced(timeout.and_then(deadline_after), |slice| {
        if slice_set != Some(slice) {
            stream.set_read_timeout(Some(slice))?;
            slice_set = Some(slice);
        }
        stream.read(chunk)
    });
    let _ = stream.set_read_timeout(timeout);
    match read? {
        Some(Ok(got)) => Ok(chunk.get(..got).unwrap_or(chunk)),
        Some(Err(err)) => Err(DogeError::io_error(format!(
            "cannot recv: {}",
            os_problem(&err)
        ))),
        None => Err(DogeError::io_error(format!(
            "howl.{fname} timed out: no data arrived for {}",
            seconds_text(timeout.unwrap_or_default())
        ))),
    }
}
