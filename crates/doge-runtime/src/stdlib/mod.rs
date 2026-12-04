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

use crate::args::str_arg;
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

/// A Str argument the operating system receives as a C string, so a NUL in it
/// is a `ValueError` here rather than a puzzling OS failure. `what` names it in
/// the message (`the path`, `argument 2`).
pub(crate) fn os_str_arg<'a>(label: &str, what: &str, v: &'a Value) -> DogeResult<&'a str> {
    let text = str_arg(label, v)?;
    if text.contains('\0') {
        return Err(DogeError::value_error(format!(
            "{label}: {what} contains a NUL character (\\0), which the operating system cannot take"
        ))
        .with_hint("remove it"));
    }
    Ok(text)
}

/// Where a byte sequence stops being UTF-8, for the error that says so.
pub(crate) fn not_utf8(bytes: &[u8]) -> String {
    let at = std::str::from_utf8(bytes)
        .err()
        .map_or(bytes.len(), |err| err.valid_up_to());
    format!("not valid UTF-8 text (byte {at} is not part of a character)")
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
    fn a_nul_in_an_os_string_is_a_value_error() {
        let err = os_str_arg("fetch.read", "the path", &Value::str("a\0b")).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(
            err.message,
            "fetch.read: the path contains a NUL character (\\0), which the operating system cannot take"
        );
        assert_eq!(err.hint(), Some("remove it"));
    }

    #[test]
    fn utf8_helpers_point_at_and_escape_the_bad_bytes() {
        assert_eq!(
            not_utf8(b"ab\xffc"),
            "not valid UTF-8 text (byte 2 is not part of a character)"
        );
        assert_eq!(escaped_lossless(b"caf\xe9.txt"), "caf\\xe9.txt");
        assert_eq!(escaped_lossless("caf\u{e9}".as_bytes()), "caf\u{e9}");
    }
}
