use crate::error::{DogeError, DogeResult};
use crate::ops::check_int_bits;
use crate::ordered_map::OrderedMap;
use crate::stdlib::serialize::{char_offset, finite_number, too_deep, StringScanner, MAX_DEPTH};
use crate::value::int_text::parse_int_text;
use crate::value::Value;

pub(super) fn document(text: &str) -> DogeResult {
    let (toks, offs) = lex(text)?;
    let mut p = Parser {
        toks,
        offs,
        text,
        pos: 0,
    };
    let value = p.value(0)?;
    if p.pos != p.toks.len() {
        return Err(p.error("expected end of input"));
    }
    Ok(value)
}

/// Numbers are resolved to a `Value` at lex time: octal is a lexical concern.
#[derive(Debug, Clone)]
enum Tok {
    Such,
    Wow,
    So,
    Many,
    Is,
    And,
    Also,
    Yes,
    No,
    Empty,
    /// Any of the pair separators `,` `.` `!` `?`.
    Sep,
    Str(String),
    Num(Value),
}

/// Each token's byte offset rides along for error messages.
fn lex(text: &str) -> DogeResult<(Vec<Tok>, Vec<usize>)> {
    let mut lexer = Lexer { text, pos: 0 };
    let mut toks = Vec::new();
    let mut offs = Vec::new();
    loop {
        lexer.skip_ws();
        let off = lexer.pos;
        let Some(c) = lexer.peek() else { break };
        let tok = match c {
            b'"' => Tok::Str(lexer.string()?),
            b'-' => lexer.number()?,
            c if c.is_ascii_digit() => lexer.number()?,
            b',' | b'.' | b'!' | b'?' => {
                lexer.advance();
                Tok::Sep
            }
            c if c.is_ascii_alphabetic() => lexer.word()?,
            _ => return Err(lexer.error("unexpected character")),
        };
        toks.push(tok);
        offs.push(off);
    }
    Ok((toks, offs))
}

struct Lexer<'a> {
    text: &'a str,
    pos: usize,
}

impl StringScanner for Lexer<'_> {
    const MODULE: &'static str = "dson";

    fn text(&self) -> &str {
        self.text
    }

    fn offset(&self) -> usize {
        self.pos
    }

    fn seek(&mut self, offset: usize) {
        self.pos = offset;
    }

    /// `\uOOOOOO`: six octal digits naming one code point.
    fn unicode_code_point(&mut self) -> DogeResult<u32> {
        let mut cp = 0u32;
        for _ in 0..6 {
            match self.peek().and_then(|c| char::from(c).to_digit(8)) {
                Some(d) => {
                    cp = (cp << 3) | d;
                    self.advance();
                }
                None => return Err(self.error("expected six octal digits after \\u")),
            }
        }
        Ok(cp)
    }
}

impl Lexer<'_> {
    fn peek_at(&self, ahead: usize) -> Option<u8> {
        self.text
            .as_bytes()
            .get(self.pos.saturating_add(ahead))
            .copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.advance();
        }
    }

    fn starts_with(&self, word: &str) -> bool {
        self.text
            .as_bytes()
            .get(self.pos..)
            .is_some_and(|rest| rest.starts_with(word.as_bytes()))
    }

    fn word(&mut self) -> DogeResult<Tok> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphabetic()) {
            self.advance();
        }
        let word = self.since(start);
        match word {
            "such" => Ok(Tok::Such),
            "wow" => Ok(Tok::Wow),
            "so" => Ok(Tok::So),
            "many" => Ok(Tok::Many),
            "is" => Ok(Tok::Is),
            "and" => Ok(Tok::And),
            "also" => Ok(Tok::Also),
            "yes" => Ok(Tok::Yes),
            "no" => Ok(Tok::No),
            "empty" => Ok(Tok::Empty),
            _ => Err(DogeError::value_error(format!(
                "dson.parse: much invalid. unexpected word '{word}' at offset {}",
                char_offset(self.text, start)
            ))),
        }
    }

    /// Octal digits, an optional `.`-fraction, and an optional `very`/`VERY`
    /// exponent (× 8^n). Without a fraction or exponent it is an Int; otherwise a
    /// Float.
    fn number(&mut self) -> DogeResult<Tok> {
        let start = self.pos;
        let neg = self.peek() == Some(b'-');
        if neg {
            self.advance();
        }
        let mut int_digits = Vec::new();
        self.octal_digits(&mut int_digits);
        if int_digits.is_empty() {
            return Err(self.error("expected an octal digit"));
        }
        if matches!(self.peek(), Some(b'8' | b'9')) {
            return Err(self.error("not an octal digit (DSON numbers are base 8)"));
        }

        let mut is_float = false;
        let mut frac_digits = Vec::new();
        if self.peek() == Some(b'.') && matches!(self.peek_at(1), Some(b'0'..=b'7')) {
            is_float = true;
            self.advance();
            self.octal_digits(&mut frac_digits);
        }

        let mut exponent = 0i64;
        if self.starts_with("very") || self.starts_with("VERY") {
            is_float = true;
            self.seek(self.pos.saturating_add("very".len()));
            let negative = self.peek() == Some(b'-');
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.advance();
            }
            let mut exp_digits = Vec::new();
            self.octal_digits(&mut exp_digits);
            if exp_digits.is_empty() {
                return Err(self.error("expected an octal digit in the exponent"));
            }
            let magnitude = exp_digits
                .iter()
                .try_fold(0i64, |acc, &d| {
                    acc.checked_mul(8)?.checked_add(i64::from(d))
                })
                .unwrap_or(i64::MAX);
            exponent = if negative {
                magnitude.saturating_neg()
            } else {
                magnitude
            };
        }

        if !is_float {
            check_int_bits(
                (int_digits.len() as u128).saturating_mul(u128::from(8u32.ilog2())),
                "dson.parse: a number in this DSON",
                "store it as a string instead",
            )?;
            return parse_int_text(self.since(start), 8, false)
                .map(|n| Tok::Num(Value::int(n)))
                .ok_or_else(|| self.error("expected an octal digit"));
        }
        let value = octal_to_f64(&int_digits, &frac_digits, exponent, neg);
        finite_number(
            "dson",
            self.since(start),
            char_offset(self.text, start),
            value,
            "store it as a DSON string instead",
        )
        .map(Tok::Num)
    }

    fn octal_digits(&mut self, out: &mut Vec<u32>) {
        while let Some(c) = self.peek() {
            match char::from(c).to_digit(8) {
                Some(d) => {
                    out.push(d);
                    self.advance();
                }
                None => break,
            }
        }
    }
}

/// Digits past this only shift the scale: they lie far below a Float's precision,
/// and folding them in would overflow the mantissa to infinity.
const MANTISSA_CAP: f64 = 1e300;

/// 8^300 stays inside the Float range in both directions, so each scaling step is
/// exact until the true result leaves that range.
const SCALE_STEP: i64 = 300;

/// The value is `mantissa × 8^scale`: infinity past the largest Float, which the
/// caller refuses, and zero below the smallest.
fn octal_to_f64(int_digits: &[u32], frac_digits: &[u32], exponent: i64, neg: bool) -> f64 {
    let mut mantissa = 0.0f64;
    let mut scale = exponent;
    for &d in int_digits {
        if mantissa < MANTISSA_CAP {
            mantissa = mantissa * 8.0 + f64::from(d);
        } else {
            scale = scale.saturating_add(1);
        }
    }
    for &d in frac_digits {
        if mantissa < MANTISSA_CAP {
            mantissa = mantissa * 8.0 + f64::from(d);
            scale = scale.saturating_sub(1);
        }
    }
    let mut value = mantissa;
    while scale != 0 && value != 0.0 && value.is_finite() {
        let step = scale.clamp(-SCALE_STEP, SCALE_STEP);
        value *= 8f64.powi(step as i32);
        scale = scale.saturating_sub(step);
    }
    if neg {
        -value
    } else {
        value
    }
}

struct Parser<'a> {
    toks: Vec<Tok>,
    offs: Vec<usize>,
    text: &'a str,
    pos: usize,
}

impl Parser<'_> {
    fn error(&self, what: &str) -> DogeError {
        let off = self.offs.get(self.pos).copied().unwrap_or(self.text.len());
        DogeError::value_error(format!(
            "dson.parse: much invalid. {what} at offset {}",
            char_offset(self.text, off)
        ))
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn advance(&mut self) {
        self.pos = self.pos.saturating_add(1);
    }

    fn value(&mut self, depth: usize) -> DogeResult {
        if depth >= MAX_DEPTH {
            return Err(too_deep("dson", "parse"));
        }
        match self.peek() {
            Some(Tok::Such) => self.object(depth),
            Some(Tok::So) => self.array(depth),
            Some(Tok::Str(s)) => {
                let s = s.clone();
                self.advance();
                Ok(Value::str(s))
            }
            Some(Tok::Num(v)) => {
                let v = v.clone();
                self.advance();
                Ok(v)
            }
            Some(Tok::Yes) => {
                self.advance();
                Ok(Value::Bool(true))
            }
            Some(Tok::No) => {
                self.advance();
                Ok(Value::Bool(false))
            }
            Some(Tok::Empty) => {
                self.advance();
                Ok(Value::None)
            }
            _ => Err(self.error("expected a value")),
        }
    }

    fn object(&mut self, depth: usize) -> DogeResult {
        self.advance();
        let mut map = OrderedMap::new();
        if matches!(self.peek(), Some(Tok::Wow)) {
            self.advance();
            return Ok(Value::dict(map));
        }
        loop {
            let key = match self.peek() {
                Some(Tok::Str(s)) => {
                    let s = s.clone();
                    self.advance();
                    s
                }
                _ => return Err(self.error("expected a string key")),
            };
            if !matches!(self.peek(), Some(Tok::Is)) {
                return Err(self.error("expected 'is'"));
            }
            self.advance();
            let val = self.value(depth.saturating_add(1))?;
            map.insert(key, val);
            match self.peek() {
                Some(Tok::Sep) => self.advance(),
                Some(Tok::Wow) => {
                    self.advance();
                    return Ok(Value::dict(map));
                }
                _ => return Err(self.error("expected a separator or 'wow'")),
            }
        }
    }

    fn array(&mut self, depth: usize) -> DogeResult {
        self.advance();
        let mut items = Vec::new();
        if matches!(self.peek(), Some(Tok::Many)) {
            self.advance();
            return Ok(Value::list(items));
        }
        loop {
            items.push(self.value(depth.saturating_add(1))?);
            match self.peek() {
                Some(Tok::And | Tok::Also) => self.advance(),
                Some(Tok::Many) => {
                    self.advance();
                    return Ok(Value::list(items));
                }
                _ => return Err(self.error("expected 'and', 'also', or 'many'")),
            }
        }
    }
}
