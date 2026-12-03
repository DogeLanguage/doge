pub mod chase;
pub mod crypto;
pub mod dson;
pub mod env;
pub mod fetch;
pub mod howl;
pub mod hunt;
pub mod json;
pub mod nap;
pub mod nerd;
pub mod pack;
pub mod roll;
mod serialize;
pub mod strings;

use std::io;

use crate::args::str_arg;
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

/// What went wrong in an I/O error, in words a Doge user can act on: the
/// operating system's own text without its `(os error N)` tag, or a plain phrase
/// for the errors Rust itself raises, whose wording names Rust's types.
pub(crate) fn os_problem(err: &io::Error) -> String {
    if err.raw_os_error().is_some() {
        let text = err.to_string();
        return match text.rfind(" (os error ") {
            Some(tag) => text[..tag].to_string(),
            None => text,
        };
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
        _ => "the operating system refused",
    }
    .to_string()
}

/// A Str argument the operating system receives as a C string, so a NUL in it
/// is a `ValueError` here rather than a puzzling OS failure. `what` names it in
/// the message (`the path`, `argument 2`).
pub(crate) fn os_str_arg<'a>(label: &str, what: &str, v: &'a Value) -> DogeResult<&'a str> {
    let text = str_arg(label, v)?;
    if text.contains('\0') {
        return Err(DogeError::value_error(format!(
            "{label}: {what} contains a NUL character (\\0), which the operating system cannot take; remove it"
        )));
    }
    Ok(text)
}

/// Where a byte sequence stops being UTF-8, for the error that says so.
pub(crate) fn not_utf8(bytes: &[u8]) -> String {
    let at = std::str::from_utf8(bytes)
        .err()
        .map_or(bytes.len(), |err| err.valid_up_to());
    format!("it is not valid UTF-8 text (byte {at} is not part of a character)")
}

/// `bytes` with every byte that is not part of a UTF-8 character written as
/// `\xNN`, so text from the operating system shows without loss.
pub(crate) fn escaped_lossless(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        for byte in chunk.invalid() {
            out.push_str(&format!("\\x{byte:02x}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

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
    }

    #[test]
    fn a_nul_in_an_os_string_is_a_value_error() {
        let err = os_str_arg("fetch.read", "the path", &Value::str("a\0b")).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(
            err.message,
            "fetch.read: the path contains a NUL character (\\0), which the operating system cannot take; remove it"
        );
    }

    #[test]
    fn utf8_helpers_point_at_and_escape_the_bad_bytes() {
        assert_eq!(
            not_utf8(b"ab\xffc"),
            "it is not valid UTF-8 text (byte 2 is not part of a character)"
        );
        assert_eq!(escaped_lossless(b"caf\xe9.txt"), "caf\\xe9.txt");
        assert_eq!(escaped_lossless("caf\u{e9}".as_bytes()), "caf\u{e9}");
    }
}
