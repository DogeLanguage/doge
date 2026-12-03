//! Only logic genuinely identical in `json` and `dson` lives here; anything the
//! formats do differently stays in the codec modules.

use crate::args::past_largest_float;
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

/// Parsing `[[[[...` or emitting a value that refers to itself would otherwise
/// grow the call stack without bound and abort.
pub(crate) const MAX_DEPTH: usize = 128;

/// `module` names the codec: `json.emit cannot serialize a Function`.
pub(crate) fn unsupported(module: &str, v: &Value) -> DogeError {
    DogeError::type_error(format!("{module}.emit cannot serialize {}", v.describe()))
}

/// A number written out in the document is never read as infinity: past the
/// largest Float it is a catchable `Overflow` naming the number and where it
/// starts. One too small for a Float reads as zero.
pub(crate) fn finite_number(
    module: &str,
    literal: &str,
    offset: usize,
    value: f64,
    hint: &str,
) -> DogeResult {
    if value.is_finite() {
        return Ok(Value::Float(value));
    }
    Err(DogeError::overflow(format!(
        "{module}.parse: {}; {hint}",
        past_largest_float(format_args!("the number {literal} at offset {offset}"))
    )))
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

/// The quoted-string grammar both parsers share. The formats differ only in what
/// follows `\u`, which each implements as [`StringScanner::unicode_code_point`].
pub(crate) trait StringScanner {
    /// The codec name errors start with: `json.parse: much invalid. ...`.
    const MODULE: &'static str;
    fn text(&self) -> &[char];
    fn offset(&self) -> usize;
    fn advance(&mut self);
    /// The leading `\u` is already consumed.
    fn unicode_code_point(&mut self) -> DogeResult<u32>;

    fn peek(&self) -> Option<char> {
        self.text().get(self.offset()).copied()
    }

    fn error(&self, what: &str) -> DogeError {
        DogeError::value_error(format!(
            "{}.parse: much invalid. {what} at offset {}",
            Self::MODULE,
            self.offset()
        ))
    }

    /// Starts on the opening `"`.
    fn string(&mut self) -> DogeResult<String> {
        self.advance();
        let mut s = String::new();
        loop {
            match self.peek() {
                None => return Err(self.error("unterminated string")),
                Some('"') => {
                    self.advance();
                    return Ok(s);
                }
                Some('\\') => {
                    self.advance();
                    self.escape(&mut s)?;
                }
                Some(c) if (c as u32) < 0x20 => {
                    return Err(self.error("control character in a string"))
                }
                Some(c) => {
                    s.push(c);
                    self.advance();
                }
            }
        }
    }

    fn escape(&mut self, s: &mut String) -> DogeResult<()> {
        let short = match self.peek() {
            Some('"') => '"',
            Some('\\') => '\\',
            Some('/') => '/',
            Some('b') => '\u{08}',
            Some('f') => '\u{0c}',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('u') => {
                self.advance();
                let cp = self.unicode_code_point()?;
                let c = char::from_u32(cp)
                    .ok_or_else(|| self.error("invalid code point in a \\u escape"))?;
                s.push(c);
                return Ok(());
            }
            _ => return Err(self.error("invalid escape")),
        };
        s.push(short);
        self.advance();
        Ok(())
    }
}
