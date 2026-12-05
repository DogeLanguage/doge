//! A failed HTTP request in plain words, never the HTTP client's own wording,
//! which can carry Rust type names.

use std::io;
use std::time::Duration;

use ureq::Timeout;

use crate::error::{os_problem, DogeError};

use super::http::Limits;

/// A failed request as a Doge error naming `url`: a `ValueError` when the URL or
/// proxy setting is at fault, else an `IOError`.
pub(super) fn failure(url: &str, err: &ureq::Error, limits: &Limits) -> DogeError {
    let script_fault = match err {
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => Some("the URL is not valid"),
        ureq::Error::InvalidProxyUrl => Some("the proxy setting is not a valid URL"),
        _ => None,
    };
    match script_fault {
        Some(problem) => DogeError::value_error(format!("cannot fetch {url}: {problem}")),
        None => DogeError::io_error(format!("cannot fetch {url}: {}", problem(err, limits))),
    }
}

/// The I/O errors a connection attempt alone gives.
const CONNECT_ERRORS: [io::ErrorKind; 5] = [
    io::ErrorKind::ConnectionRefused,
    io::ErrorKind::HostUnreachable,
    io::ErrorKind::NetworkUnreachable,
    io::ErrorKind::NetworkDown,
    io::ErrorKind::AddrNotAvailable,
];

pub(super) fn problem(err: &ureq::Error, limits: &Limits) -> String {
    let timed_out = || io::Error::from(io::ErrorKind::TimedOut);
    match err {
        ureq::Error::Io(err) if CONNECT_ERRORS.contains(&err.kind()) => {
            format!("could not connect: {}", connection_problem(err, limits))
        }
        ureq::Error::Io(err) => connection_problem(err, limits),
        ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) => {
            format!(
                "could not connect: {}",
                connection_problem(&timed_out(), limits)
            )
        }
        ureq::Error::Timeout(_) => connection_problem(&timed_out(), limits),
        ureq::Error::HostNotFound => super::HOST_NOT_FOUND.to_string(),
        ureq::Error::ConnectionFailed => "could not connect".to_string(),
        ureq::Error::ConnectProxyFailed(reason) if reason.contains(" 407/") => {
            "the proxy refused its credentials".to_string()
        }
        ureq::Error::ConnectProxyFailed(_) => "could not connect through the proxy".to_string(),
        ureq::Error::Protocol(_) | ureq::Error::LargeResponseHeader(..) => {
            "the server's reply is not valid HTTP".to_string()
        }
        ureq::Error::Tls(_)
        | ureq::Error::Rustls(_)
        | ureq::Error::Pem(_)
        | ureq::Error::TlsRequired => "the secure (TLS) connection could not be set up".to_string(),
        _ => "the request failed".to_string(),
    }
}

/// The operating system's own words when it gave the error; otherwise a fixed
/// phrase, because other errors (TLS among them) can carry Rust type names.
pub(super) fn connection_problem(err: &io::Error, limits: &Limits) -> String {
    if err.raw_os_error().is_some() {
        return os_problem(err);
    }
    match err.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            let unit = if limits.timeout == Duration::from_secs(1) {
                "second"
            } else {
                "seconds"
            };
            format!(
                "the server did not answer within {} {unit}",
                limits.timeout_shown
            )
        }
        io::ErrorKind::InvalidData => "the secure (TLS) connection could not be set up".to_string(),
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::BrokenPipe => "the connection was cut off".to_string(),
        _ => "the connection failed".to_string(),
    }
}

pub(super) fn body_too_large(max_bytes: usize) -> String {
    const MIB: usize = 1024 * 1024;
    let size = if max_bytes % MIB == 0 {
        format!("{} MiB", max_bytes / MIB)
    } else {
        format!("{max_bytes} bytes")
    };
    format!("the body is larger than {size}, the most howl reads")
}
