//! Only logic genuinely identical in `json` and `dson` lives here; anything the
//! formats do differently stays in the codec modules.

use crate::error::DogeError;
use crate::value::Value;

/// Parsing `[[[[...` or emitting a value that refers to itself would otherwise
/// grow the call stack without bound and abort.
pub(crate) const MAX_DEPTH: usize = 128;

/// `module` names the codec: `json.emit cannot serialize a Function`.
pub(crate) fn unsupported(module: &str, v: &Value) -> DogeError {
    DogeError::type_error(format!("{module}.emit cannot serialize {}", v.describe()))
}

pub(crate) fn too_deep(module: &str, action: &str) -> DogeError {
    DogeError::value_error(format!(
        "{module}.{action}: much deep. nesting past {MAX_DEPTH} levels"
    ))
}

/// A control character with no short escape is written by `unicode`, the one
/// part that differs between formats (JSON uses four hex digits, DSON six octal).
pub(crate) fn escape_str(s: &str, out: &mut String, unicode: impl Fn(&mut String, u32)) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => unicode(out, c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
}
