//! Only logic genuinely identical in `json` and `dson` lives here; anything the
//! formats do differently stays in the codec modules.

use crate::args::past_largest_float;
use crate::error::{DogeError, DogeResult};
use crate::value::{Key, Value};

/// Parsing `[[[[...` or emitting a value that refers to itself would otherwise
/// grow the call stack without bound and abort.
pub(crate) const MAX_DEPTH: usize = 128;

/// `module` names the codec: `json.emit cannot serialize a Function`.
pub(crate) fn unsupported(module: &str, v: &Value) -> DogeError {
    let err = DogeError::type_error(format!("{module}.emit cannot serialize {}", v.describe()));
    match v {
        Value::Set(_) => err.with_hint(format!(
            "{module} has no sets: emit a List instead, such as sorted(s)"
        )),
        Value::Range(_) => err.with_hint("emit a List instead: list(r)"),
        _ => err,
    }
}

/// A Dict key as document text: both formats key objects by text only.
pub(crate) fn text_key<'k>(module: &str, key: &'k Key) -> DogeResult<&'k str> {
    match key {
        Key::Str(text) => Ok(text.as_str()),
        other => Err(DogeError::type_error(format!(
            "{module}.emit needs Str keys, got the key {other}",
        ))
        .with_hint("convert the keys first: {str(k): v for k, v in d.items()}")),
    }
}

/// A number written out in the document is never read as infinity: past the
/// largest Float it is a catchable `Overflow` naming the number and where it
/// starts. One too small for a Float reads as zero.
pub(crate) fn finite_number(
    module: &str,
    literal: &str,
    offset: usize,
    value: f64,
    hint: &'static str,
) -> DogeResult {
    if value.is_finite() {
        return Ok(Value::Float(value));
    }
    Err(DogeError::overflow(format!(
        "{module}.parse: {}",
        past_largest_float(format_args!("the number {literal} at offset {offset}"))
    ))
    .with_hint(hint))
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

/// How many characters of `text` come before the byte offset `byte`: the parsers
/// scan bytes, but a Doge user counts and indexes a Str by character.
pub(crate) fn char_offset(text: &str, byte: usize) -> usize {
    text.bytes()
        .take(byte)
        .filter(|&b| b & 0xC0 != 0x80)
        .count()
}

/// The quoted-string grammar both parsers share, over the document's bytes. The
/// formats differ only in what follows `\u`, which each implements as
/// [`StringScanner::unicode_code_point`].
pub(crate) trait StringScanner {
    /// The codec name errors start with: `json.parse: much invalid. ...`.
    const MODULE: &'static str;
    fn text(&self) -> &str;
    /// A byte offset into [`StringScanner::text`].
    fn offset(&self) -> usize;
    fn seek(&mut self, offset: usize);
    /// The leading `\u` is already consumed.
    fn unicode_code_point(&mut self) -> DogeResult<u32>;

    fn peek(&self) -> Option<u8> {
        self.text().as_bytes().get(self.offset()).copied()
    }

    fn advance(&mut self) {
        self.seek(self.offset().saturating_add(1));
    }

    /// The text from `start` to the cursor. The scanners stop only before or
    /// after an ASCII byte, so both ends are character boundaries.
    fn since(&self, start: usize) -> &str {
        self.text().get(start..self.offset()).unwrap_or_default()
    }

    /// The offset is reported in characters, as Str indexing counts.
    fn error(&self, what: &str) -> DogeError {
        DogeError::value_error(format!(
            "{}.parse: much invalid. {what} at offset {}",
            Self::MODULE,
            char_offset(self.text(), self.offset())
        ))
    }

    /// Starts on the opening `"`. A run of plain characters is copied whole: it
    /// ends only at an ASCII byte, so it never splits a character.
    fn string(&mut self) -> DogeResult<String> {
        self.advance();
        let mut s = String::new();
        loop {
            let rest = self.text().get(self.offset()..).unwrap_or_default();
            let run = rest
                .bytes()
                .position(|b| b == b'"' || b == b'\\' || b < 0x20)
                .and_then(|len| rest.split_at_checked(len));
            let Some((run, _)) = run else {
                self.seek(self.text().len());
                return Err(self.error("unterminated string"));
            };
            s.push_str(run);
            self.seek(self.offset().saturating_add(run.len()));
            match self.peek() {
                Some(b'"') => {
                    self.advance();
                    return Ok(s);
                }
                Some(b'\\') => {
                    self.advance();
                    self.escape(&mut s)?;
                }
                _ => return Err(self.error("control character in a string")),
            }
        }
    }

    fn escape(&mut self, s: &mut String) -> DogeResult<()> {
        let short = match self.peek() {
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'/') => '/',
            Some(b'b') => '\u{08}',
            Some(b'f') => '\u{0c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => {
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
