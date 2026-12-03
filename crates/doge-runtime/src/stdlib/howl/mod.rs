//! Every network failure (refused connection, broken pipe, TLS or timeout error,
//! operation on a closed socket) is a catchable `IOError`. Text reads never split
//! a multi-byte character, and invalid UTF-8 is an `IOError`.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::args::{byte_count, bytes_arg, int_arg, needs, seconds_arg, str_arg};
use crate::display::brief;
use crate::error::{os_problem, DogeError, DogeResult};
use crate::interrupt::{deadline_after, next_wait, off_thread};
use crate::ordered_map::OrderedMap;
use crate::value::{SocketData, SocketState, Value};

#[cfg(feature = "http")]
mod http;
#[cfg(not(feature = "http"))]
#[path = "no_http.rs"]
mod http;

pub use http::{howl_get, howl_post, howl_request};

const LINE_CHUNK: usize = 1024;

/// `max_bytes` is only an upper bound, so a huge one must never become a huge
/// buffer.
const READ_CHUNK: usize = 64 * 1024;

/// The longest pause between checks for a client.
const ACCEPT_POLL: Duration = Duration::from_millis(10);

/// `secs` as a positive duration, or `none` for no limit.
fn optional_timeout(fname: &str, secs: &Value) -> DogeResult<Option<Duration>> {
    if matches!(secs, Value::None) {
        return Ok(None);
    }
    let timeout = seconds_arg(format_args!("howl.{fname}"), secs)?;
    if timeout.is_zero() {
        return Err(DogeError::value_error(format!(
            "howl.{fname} needs a positive number of seconds (or none for no timeout), got {}",
            brief(secs)
        )));
    }
    Ok(Some(timeout))
}

/// The seconds as `bark` prints a Float (`0.5 seconds`, `1e-6 seconds`).
fn seconds_text(timeout: Duration) -> String {
    format!("{} seconds", Value::Float(timeout.as_secs_f64()))
}

fn socket_arg<'a>(fname: &str, v: &'a Value) -> DogeResult<&'a Rc<SocketData>> {
    match v {
        Value::Socket(s) => Ok(s),
        _ => Err(needs(format_args!("howl.{fname}"), "a Socket", v)),
    }
}

/// A listener is a catchable `TypeError`; a closed socket is an `IOError`.
fn with_conn(
    sock: &SocketData,
    fname: &str,
    f: impl FnOnce(&mut TcpStream, &mut Vec<u8>) -> DogeResult,
) -> DogeResult {
    match &mut *sock.state.borrow_mut() {
        SocketState::Conn { stream, buf } => f(stream, buf),
        SocketState::Listener(_) => Err(DogeError::type_error(format!(
            "howl.{fname} needs a connection, not a listening socket"
        ))),
        SocketState::Closed => Err(closed()),
    }
}

/// A port outside `0..=65535` is a `ValueError`.
fn host_port<'a>(fname: &str, host: &'a Value, port: &Value) -> DogeResult<(&'a str, u16)> {
    let host = str_arg(format_args!("howl.{fname}"), host)?;
    let port = int_arg(format_args!("howl.{fname}"), port)?;
    let port = u16::try_from(port).map_err(|_| {
        DogeError::value_error(format!("a port must be between 0 and 65535, got {port}"))
    })?;
    Ok((host, port))
}

/// Port `0` lets the OS choose a free one, readable back with `howl.port`.
pub fn howl_listen(host: &Value, port: &Value) -> DogeResult {
    let (host, port) = host_port("listen", host, port)?;
    match TcpListener::bind((host, port)) {
        Ok(listener) => Ok(Value::socket(SocketState::Listener(listener))),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot listen on {host}:{port}: {}",
            os_problem(&err)
        ))),
    }
}

/// With `secs`, each address the host resolves to gets that long to answer;
/// resolving the name itself is up to the operating system.
pub fn howl_connect(host: &Value, port: &Value, secs: &Value) -> DogeResult {
    let (host, port) = host_port("connect", host, port)?;
    let timeout = optional_timeout("connect", secs)?;
    let target = (host.to_string(), port);
    let stream = off_thread(move || connect(target, timeout))?
        .map_err(|err| format!("cannot start the connection: {}", os_problem(&err)))
        .and_then(|connected| connected)
        .map_err(|problem| {
            DogeError::io_error(format!("cannot connect to {host}:{port}: {problem}"))
        })?;
    Ok(Value::socket(SocketState::Conn {
        stream,
        buf: Vec::new(),
    }))
}

/// The connection, or the problem in the operating system's words.
fn connect(target: (String, u16), timeout: Option<Duration>) -> Result<TcpStream, String> {
    let Some(timeout) = timeout else {
        return TcpStream::connect(target).map_err(|err| os_problem(&err));
    };
    let addrs = target.to_socket_addrs().map_err(|err| os_problem(&err))?;
    let mut last = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(connected) => return Ok(connected),
            Err(err) => last = Some(err),
        }
    }
    Err(match last {
        Some(err) if is_timeout(&err) => format!("no answer within {}", seconds_text(timeout)),
        Some(err) => os_problem(&err),
        None => "the host name has no address".to_string(),
    })
}

fn is_timeout(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    )
}

/// Blocks until a client connects, or with `secs` at most that long, then a
/// catchable `IOError`. A connection socket is a catchable `TypeError`.
pub fn howl_accept(listener: &Value, secs: &Value) -> DogeResult {
    let sock = socket_arg("accept", listener)?;
    let timeout = optional_timeout("accept", secs)?;
    let state = sock.state.borrow();
    let listener = match &*state {
        SocketState::Listener(listener) => listener,
        SocketState::Conn { .. } => {
            return Err(DogeError::type_error(
                "howl.accept needs a listening socket, not a connection",
            ))
        }
        SocketState::Closed => return Err(closed()),
    };
    let accepted = accept_until(listener, timeout.and_then(deadline_after))?;
    match accepted {
        Ok((stream, _)) => Ok(Value::socket(SocketState::Conn {
            stream,
            buf: Vec::new(),
        })),
        Err(err) if is_timeout(&err) && timeout.is_some() => Err(DogeError::io_error(format!(
            "howl.accept timed out: no client connected within {}",
            seconds_text(timeout.unwrap_or_default())
        ))),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot accept: {}",
            os_problem(&err)
        ))),
    }
}

/// The standard library has no timed accept, so the listener turns
/// non-blocking and is checked with short pauses until a client arrives, the
/// deadline passes, or an interrupt arrives; both the listener and the new
/// connection end up blocking again.
fn accept_until(
    listener: &TcpListener,
    deadline: Option<Instant>,
) -> DogeResult<io::Result<(TcpStream, std::net::SocketAddr)>> {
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
) -> DogeResult<io::Result<(TcpStream, std::net::SocketAddr)>> {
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

pub fn howl_port(sock: &Value) -> DogeResult {
    let sock = socket_arg("port", sock)?;
    let state = sock.state.borrow();
    let addr = match &*state {
        SocketState::Listener(l) => l.local_addr(),
        SocketState::Conn { stream, .. } => stream.local_addr(),
        SocketState::Closed => return Err(closed()),
    };
    match addr {
        Ok(addr) => Ok(Value::int(addr.port())),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot read the port: {}",
            os_problem(&err)
        ))),
    }
}

pub fn howl_peer(sock: &Value) -> DogeResult {
    let sock = socket_arg("peer", sock)?;
    with_conn(sock, "peer", |stream, _| match stream.peer_addr() {
        Ok(addr) => {
            let mut entries = OrderedMap::new();
            entries.insert("host".to_string(), Value::str(addr.ip().to_string()));
            entries.insert("port".to_string(), Value::int(addr.port()));
            Ok(Value::dict(entries))
        }
        Err(err) => Err(DogeError::io_error(format!(
            "cannot read the peer address: {}",
            os_problem(&err)
        ))),
    })
}

pub fn howl_send(conn: &Value, text: &Value) -> DogeResult {
    let sock = socket_arg("send", conn)?;
    let text = str_arg("howl.send", text)?;
    with_conn(sock, "send", |stream, _| send_all(stream, text.as_bytes()))
}

pub fn howl_send_bytes(conn: &Value, bytes: &Value) -> DogeResult {
    let sock = socket_arg("send_bytes", conn)?;
    let bytes = bytes_arg("howl.send_bytes", bytes)?;
    with_conn(sock, "send_bytes", |stream, _| send_all(stream, bytes))
}

/// Writes in slices of the wait, so an interrupt stops a send the peer is not
/// reading.
fn send_all(stream: &mut TcpStream, bytes: &[u8]) -> DogeResult {
    let mut rest = bytes;
    let mut slice_set = None;
    let mut sent = Ok(());
    while !rest.is_empty() {
        let wrote = sliced(None, |slice| {
            if slice_set != Some(slice) {
                stream.set_write_timeout(Some(slice))?;
                slice_set = Some(slice);
            }
            stream.write(rest)
        });
        match wrote {
            Ok(Some(Ok(0)) | None) => sent = Err(io::Error::from(io::ErrorKind::WriteZero)),
            Ok(Some(Ok(n))) => rest = &rest[n..],
            Ok(Some(Err(err))) => sent = Err(err),
            Err(stop) => {
                let _ = stream.set_write_timeout(None);
                return Err(stop);
            }
        }
        if sent.is_err() {
            break;
        }
    }
    let _ = stream.set_write_timeout(None);
    match sent {
        Ok(()) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot send: {}",
            os_problem(&err)
        ))),
    }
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
/// `set_timeout` stays on the socket and bounds the whole read.
fn read_some(fname: &str, stream: &mut TcpStream, chunk: &mut [u8]) -> DogeResult<usize> {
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
        Some(Ok(got)) => Ok(got),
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

/// Returns `none` at end of input. An incomplete trailing UTF-8 sequence is held
/// for the next read, and a call always yields at least one whole character, even
/// when that character is longer than `max_bytes`. Bytes an earlier `recv_line`
/// buffered count toward the same cap.
pub fn howl_recv(conn: &Value, max_bytes: &Value) -> DogeResult {
    let sock = socket_arg("recv", conn)?;
    let max = byte_count("howl.recv", max_bytes)?;
    // Only a partial multi-byte sequence at the tail keeps the loop going, so it
    // runs at most a few times (a character is 4 bytes at most).
    with_conn(sock, "recv", |stream, buf| loop {
        let valid_len = match std::str::from_utf8(buf) {
            Ok(_) => buf.len(),
            Err(e) => {
                if e.error_len().is_some() {
                    return Err(DogeError::io_error("received bytes were not valid text"));
                }
                e.valid_up_to()
            }
        };
        if valid_len > 0 {
            let end = text_cut(&buf[..valid_len], max);
            let bytes: Vec<u8> = buf.drain(..end).collect();
            let text =
                String::from_utf8(bytes).expect("compiler bug: valid_up_to bytes are valid UTF-8");
            return Ok(Value::str(text));
        }
        let mut chunk = vec![0u8; max.min(READ_CHUNK)];
        match read_some("recv", stream, &mut chunk)? {
            0 => {
                if buf.is_empty() {
                    return Ok(Value::None);
                }
                return Err(DogeError::io_error(
                    "connection closed in the middle of a character",
                ));
            }
            got => buf.extend_from_slice(&chunk[..got]),
        }
    })
}

/// Where `recv` cuts valid text so it returns at most `max` bytes: the last
/// character boundary at or before `max`, or the end of the first character when
/// that character alone is longer than `max`.
fn text_cut(text: &[u8], max: usize) -> usize {
    if text.len() <= max {
        return text.len();
    }
    let starts_char = |i: &usize| text[*i] & 0xC0 != 0x80;
    (1..=max)
        .rev()
        .chain(max + 1..text.len())
        .find(starts_char)
        .unwrap_or(text.len())
}

/// Returns `none` at end of input. Bytes buffered by an earlier
/// `recv`/`recv_line` are returned first, so a mixed-use socket loses nothing.
pub fn howl_recv_bytes(conn: &Value, max_bytes: &Value) -> DogeResult {
    let sock = socket_arg("recv_bytes", conn)?;
    let max = byte_count("howl.recv_bytes", max_bytes)?;
    with_conn(sock, "recv_bytes", |stream, buf| {
        if !buf.is_empty() {
            let take = buf.len().min(max);
            let bytes: Vec<u8> = buf.drain(..take).collect();
            return Ok(Value::bytes(bytes));
        }
        let mut chunk = vec![0u8; max.min(READ_CHUNK)];
        match read_some("recv_bytes", stream, &mut chunk)? {
            0 => Ok(Value::None),
            got => Ok(Value::bytes(&chunk[..got])),
        }
    })
}

/// Strips a trailing `\n` or `\r\n`; returns `none` at end of input. `max_bytes`
/// (`none` means no cap) bounds the line's content, terminator excluded. A longer
/// line is an `IOError` raised as soon as the cap is passed, so at most the cap
/// plus one read chunk is ever buffered; the bytes read so far are discarded,
/// leaving the connection mid-line.
pub fn howl_recv_line(conn: &Value, max_bytes: &Value) -> DogeResult {
    let sock = socket_arg("recv_line", conn)?;
    let cap = match max_bytes {
        Value::None => None,
        _ => Some(byte_count("howl.recv_line", max_bytes)?),
    };
    with_conn(sock, "recv_line", |stream, buf| loop {
        let newline = buf.iter().position(|&b| b == b'\n');
        if let Some(cap) = cap {
            // A trailing '\r' may still be half of a "\r\n" terminator, so it
            // only counts as content once a byte other than '\n' follows it.
            let content = match newline {
                Some(pos) => pos - usize::from(pos > 0 && buf[pos - 1] == b'\r'),
                None => buf.len() - usize::from(buf.last() == Some(&b'\r')),
            };
            if content > cap {
                let end = newline.map_or(buf.len(), |pos| pos + 1);
                buf.drain(..end);
                return Err(line_too_long(cap));
            }
        }
        if let Some(pos) = newline {
            let mut line: Vec<u8> = buf.drain(..=pos).collect();
            line.pop(); // the '\n'
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            return line_to_value(line);
        }
        let mut chunk = [0u8; LINE_CHUNK];
        match read_some("recv_line", stream, &mut chunk)? {
            0 => {
                if buf.is_empty() {
                    return Ok(Value::None);
                }
                let line = std::mem::take(buf);
                if let Some(cap) = cap.filter(|&cap| line.len() > cap) {
                    return Err(line_too_long(cap));
                }
                return line_to_value(line);
            }
            got => buf.extend_from_slice(&chunk[..got]),
        }
    })
}

fn line_too_long(cap: usize) -> DogeError {
    DogeError::io_error(format!("howl.recv_line: line exceeded {cap} bytes"))
}

/// The bound is per read, not per call: any data arriving restarts the wait.
/// `none` clears it. A zero, negative, non-finite, or out-of-range `secs` is a
/// `ValueError`.
pub fn howl_set_timeout(conn: &Value, secs: &Value) -> DogeResult {
    let sock = socket_arg("set_timeout", conn)?;
    let timeout = match secs {
        Value::None => None,
        _ => {
            let timeout = seconds_arg("howl.set_timeout", secs)?;
            if timeout.is_zero() {
                return Err(DogeError::value_error(format!(
                    "howl.set_timeout needs a positive number of seconds (or none to clear the timeout), got {secs}"
                )));
            }
            Some(timeout)
        }
    };
    with_conn(sock, "set_timeout", |stream, _| {
        match stream.set_read_timeout(timeout) {
            Ok(()) => Ok(Value::None),
            Err(err) => Err(DogeError::io_error(format!(
                "cannot set the timeout: {}",
                os_problem(&err)
            ))),
        }
    })
}

/// Idempotent: closing an already-closed socket is fine.
pub fn howl_close(sock: &Value) -> DogeResult {
    let sock = socket_arg("close", sock)?;
    *sock.state.borrow_mut() = SocketState::Closed;
    Ok(Value::None)
}

fn closed() -> DogeError {
    DogeError::io_error("socket is closed")
}

fn line_to_value(bytes: Vec<u8>) -> DogeResult {
    String::from_utf8(bytes)
        .map(Value::str)
        .map_err(|_| DogeError::io_error("received bytes were not valid text"))
}

#[cfg(test)]
mod tests;
