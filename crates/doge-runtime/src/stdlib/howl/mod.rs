//! `howl` — the networking stdlib module. Raw TCP (`listen`/`accept`/`connect`/
//! `peer`/`send`/`recv`/`recv_line`/`set_timeout`/`close`) plus a minimal HTTP(S)
//! client (`get`/`post`/`request`). Every network failure — a refused connection, a
//! broken pipe, a TLS or timeout error, an operation on a closed socket — is a
//! catchable IOError rather than a panic, and every socket carries text as one
//! `Str` type: `recv` never splits a multi-byte character, and genuinely invalid
//! bytes are an IOError, never a Rust panic.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;

use crate::args::{byte_count, bytes_arg, int_arg, needs, seconds_arg, str_arg};
use crate::error::{DogeError, DogeResult};
use crate::ordered_map::OrderedMap;
use crate::value::{SocketData, SocketState, Value};

mod http;

pub use http::{howl_get, howl_post, howl_request};

/// The chunk size `recv_line` reads with while scanning for a newline.
const LINE_CHUNK: usize = 1024;

/// The most bytes one `recv`/`recv_bytes` read asks the OS for. `max_bytes` is
/// only an upper bound, so a huge one must never become a huge buffer.
const READ_CHUNK: usize = 64 * 1024;

/// A Socket argument as its shared handle, or a catchable type error. Every raw
/// TCP member takes a socket as its first argument.
fn socket_arg<'a>(fname: &str, v: &'a Value) -> DogeResult<&'a Rc<SocketData>> {
    match v {
        Value::Socket(s) => Ok(s),
        _ => Err(needs(format_args!("howl.{fname}"), "a Socket", v)),
    }
}

/// Run `f` on an open connection. A listener is a catchable TypeError naming
/// `howl.{fname}`; a closed socket is an IOError.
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

/// A host/port pair from a Str host and an Int port, or a catchable error. A port
/// outside `0..=65535` is a `ValueError`.
fn host_port<'a>(fname: &str, host: &'a Value, port: &Value) -> DogeResult<(&'a str, u16)> {
    let host = str_arg(format_args!("howl.{fname}"), host)?;
    let port = int_arg(format_args!("howl.{fname}"), port)?;
    let port = u16::try_from(port).map_err(|_| {
        DogeError::value_error(format!("a port must be between 0 and 65535, got {port}"))
    })?;
    Ok((host, port))
}

/// `howl.listen(host, port)` — bind a TCP listener on `host:port` (port `0` lets
/// the OS choose a free one, readable back with `howl.port`). A bind failure is a
/// catchable IOError.
pub fn howl_listen(host: &Value, port: &Value) -> DogeResult {
    let (host, port) = host_port("listen", host, port)?;
    match TcpListener::bind((host, port)) {
        Ok(listener) => Ok(Value::socket(SocketState::Listener(listener))),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot listen on {host}:{port}: {err}"
        ))),
    }
}

/// `howl.connect(host, port)` — open a TCP connection to `host:port`. A refused
/// connection or unknown host is a catchable IOError.
pub fn howl_connect(host: &Value, port: &Value) -> DogeResult {
    let (host, port) = host_port("connect", host, port)?;
    match TcpStream::connect((host, port)) {
        Ok(stream) => Ok(Value::socket(SocketState::Conn {
            stream,
            buf: Vec::new(),
        })),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot connect to {host}:{port}: {err}"
        ))),
    }
}

/// `howl.accept(listener)` — block until a client connects, then return the new
/// connection. A non-listener socket is a catchable TypeError; a closed one is an
/// IOError.
pub fn howl_accept(listener: &Value) -> DogeResult {
    let sock = socket_arg("accept", listener)?;
    let state = sock.state.borrow();
    match &*state {
        SocketState::Listener(l) => match l.accept() {
            Ok((stream, _)) => Ok(Value::socket(SocketState::Conn {
                stream,
                buf: Vec::new(),
            })),
            Err(err) => Err(DogeError::io_error(format!("cannot accept: {err}"))),
        },
        SocketState::Conn { .. } => Err(DogeError::type_error(
            "howl.accept needs a listening socket, not a connection",
        )),
        SocketState::Closed => Err(closed()),
    }
}

/// `howl.port(sock)` — the local port a listener or connection is bound to. A
/// closed socket is a catchable IOError.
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
        Err(err) => Err(DogeError::io_error(format!("cannot read the port: {err}"))),
    }
}

/// `howl.peer(sock)` — the remote host and port of a connection. A listener is a
/// catchable TypeError; a closed socket is a catchable IOError.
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
            "cannot read the peer address: {err}"
        ))),
    })
}

/// `howl.send(conn, text)` — write `text` as UTF-8 to a connection. Returns
/// `none`. A broken pipe or a non-connection socket is a catchable error.
pub fn howl_send(conn: &Value, text: &Value) -> DogeResult {
    let sock = socket_arg("send", conn)?;
    let text = str_arg("howl.send", text)?;
    with_conn(sock, "send", |stream, _| send_all(stream, text.as_bytes()))
}

/// `howl.send_bytes(conn, bytes)` — write raw `bytes` to a connection, unchanged.
/// Returns `none`. The binary counterpart of [`howl_send`]: use it to send
/// arbitrary data (image, PDF, a framed HTTP body) that is not text. A broken pipe
/// or a non-connection socket is a catchable error.
pub fn howl_send_bytes(conn: &Value, bytes: &Value) -> DogeResult {
    let sock = socket_arg("send_bytes", conn)?;
    let bytes = bytes_arg("howl.send_bytes", bytes)?;
    with_conn(sock, "send_bytes", |stream, _| send_all(stream, bytes))
}

fn send_all(stream: &mut TcpStream, bytes: &[u8]) -> DogeResult {
    match stream.write_all(bytes) {
        Ok(()) => Ok(Value::None),
        Err(err) => Err(DogeError::io_error(format!("cannot send: {err}"))),
    }
}

/// `howl.recv(conn, max_bytes)` — read up to `max_bytes` bytes from a connection
/// and return them as text, or `none` at end of input. Never splits a multi-byte
/// character: an incomplete trailing sequence is held for the next read, and a
/// call always yields at least one whole character (or `none`), even when that
/// character is longer than `max_bytes`. Bytes an earlier `recv_line` buffered
/// count toward the same cap. `max_bytes` must be a positive Int. Genuinely
/// invalid bytes are a catchable IOError.
pub fn howl_recv(conn: &Value, max_bytes: &Value) -> DogeResult {
    let sock = socket_arg("recv", conn)?;
    let max = byte_count("howl.recv", max_bytes)?;
    // Read until at least one whole character is buffered, or EOF. Only a
    // partial multi-byte sequence at the tail keeps the loop going, so it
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
        match stream.read(&mut chunk) {
            Ok(0) => {
                if buf.is_empty() {
                    return Ok(Value::None);
                }
                return Err(DogeError::io_error(
                    "connection closed in the middle of a character",
                ));
            }
            Ok(got) => buf.extend_from_slice(&chunk[..got]),
            Err(err) => return Err(read_error("recv", stream, err)),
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

/// `howl.recv_bytes(conn, max_bytes)` — read up to `max_bytes` raw bytes from a
/// connection and return them as `Bytes`, or `none` at end of input. The binary
/// counterpart of [`howl_recv`]: no UTF-8 reassembly, so bytes are returned exactly
/// as they arrive and non-text data is never an error — the way to read a binary or
/// byte-framed body. `max_bytes` must be a positive Int. Bytes buffered by an
/// earlier `recv`/`recv_line` are returned first so a mixed-use socket loses
/// nothing. A broken connection is a catchable IOError.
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
        match stream.read(&mut chunk) {
            Ok(0) => Ok(Value::None),
            Ok(got) => Ok(Value::bytes(&chunk[..got])),
            Err(err) => Err(read_error("recv_bytes", stream, err)),
        }
    })
}

/// `howl.recv_line(conn)` / `howl.recv_line(conn, max_bytes)` — read one line from
/// a connection, without the trailing newline (a `\r\n` is trimmed too), or `none`
/// at end of input. Invalid bytes are a catchable IOError. `max_bytes` (a positive
/// Int; omitted or `none` means no cap) bounds the line's content, terminator
/// excluded: a longer line is a catchable IOError raised as soon as the cap is
/// passed, so at most the cap plus one read chunk is ever buffered. The over-long
/// line's bytes read so far are discarded, leaving the connection mid-line.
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
        match stream.read(&mut chunk) {
            Ok(0) => {
                if buf.is_empty() {
                    return Ok(Value::None);
                }
                let line = std::mem::take(buf);
                if let Some(cap) = cap.filter(|&cap| line.len() > cap) {
                    return Err(line_too_long(cap));
                }
                return line_to_value(line);
            }
            Ok(got) => buf.extend_from_slice(&chunk[..got]),
            Err(err) => return Err(read_error("recv_line", stream, err)),
        }
    })
}

/// The error a line longer than `recv_line`'s `max_bytes` raises.
fn line_too_long(cap: usize) -> DogeError {
    DogeError::io_error(format!("howl.recv_line: line exceeded {cap} bytes"))
}

/// `howl.set_timeout(conn, secs)` — bound how long each later read on a connection
/// may wait for data. Once set, a `recv`/`recv_bytes`/`recv_line` that sees no
/// data for `secs` (a positive Int or Float) is a catchable IOError; any data
/// arriving restarts the wait, so the bound is per read, not per call. `none`
/// clears it back to blocking forever. Returns `none`. A zero, negative,
/// non-finite, or out-of-range `secs` is a ValueError; a listener is a TypeError.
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
                "cannot set the timeout: {err}"
            ))),
        }
    })
}

/// `howl.close(sock)` — close a listener or connection now. Idempotent: closing an
/// already-closed socket is fine. Returns `none`. Any later operation on it is a
/// catchable IOError.
pub fn howl_close(sock: &Value) -> DogeResult {
    let sock = socket_arg("close", sock)?;
    *sock.state.borrow_mut() = SocketState::Closed;
    Ok(Value::None)
}

/// A failed read on a connection as a catchable IOError. An expired
/// `set_timeout` surfaces as `WouldBlock` on Unix and `TimedOut` on Windows; both
/// become the timeout error, but only when a timeout is actually set, so a
/// kernel-level `TimedOut` on a blocking socket keeps its own message.
fn read_error(fname: &str, stream: &TcpStream, err: io::Error) -> DogeError {
    let timeout = stream.read_timeout().ok().flatten();
    match (err.kind(), timeout) {
        (io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut, Some(timeout)) => {
            let secs = timeout.as_secs_f64();
            let unit = if secs == 1.0 { "second" } else { "seconds" };
            DogeError::io_error(format!(
                "howl.{fname} timed out: no data arrived for {secs} {unit}"
            ))
        }
        _ => DogeError::io_error(format!("cannot recv: {err}")),
    }
}

/// The error every operation on a closed socket raises.
fn closed() -> DogeError {
    DogeError::io_error("socket is closed")
}

/// A received line's bytes as a Str value, or a catchable IOError when they are
/// not valid text.
fn line_to_value(bytes: Vec<u8>) -> DogeResult {
    String::from_utf8(bytes)
        .map(Value::str)
        .map_err(|_| DogeError::io_error("received bytes were not valid text"))
}

#[cfg(test)]
mod tests;
