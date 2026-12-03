use num_bigint::BigInt;

use crate::error::{DogeError, DogeResult};
use crate::ops::check_int_bits;
use crate::ordered_map::OrderedMap;
use crate::stdlib::serialize::{too_deep, MAX_DEPTH};
use crate::value::Value;

pub(super) fn document(text: &str) -> DogeResult {
    let chars: Vec<char> = text.chars().collect();
    let (toks, offs) = lex(&chars)?;
    let mut p = Parser {
        toks,
        offs,
        end: chars.len(),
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

fn lex(chars: &[char]) -> DogeResult<(Vec<Tok>, Vec<usize>)> {
    let mut lexer = Lexer { chars, pos: 0 };
    let mut toks = Vec::new();
    let mut offs = Vec::new();
    loop {
        lexer.skip_ws();
        let off = lexer.pos;
        let Some(c) = lexer.peek() else { break };
        let tok = match c {
            '"' => Tok::Str(lexer.string()?),
            '-' => lexer.number()?,
            c if c.is_ascii_digit() => lexer.number()?,
            ',' | '.' | '!' | '?' => {
                lexer.pos += 1;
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
    chars: &'a [char],
    pos: usize,
}

impl Lexer<'_> {
    fn error(&self, what: &str) -> DogeError {
        DogeError::value_error(format!(
            "dson.parse: much invalid. {what} at offset {}",
            self.pos
        ))
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.pos + ahead).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
    }

    fn starts_with(&self, word: &str) -> bool {
        word.chars()
            .enumerate()
            .all(|(i, ch)| self.peek_at(i) == Some(ch))
    }

    fn word(&mut self) -> DogeResult<Tok> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphabetic()) {
            self.pos += 1;
        }
        let word: String = self.chars[start..self.pos].iter().collect();
        match word.as_str() {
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
                "dson.parse: much invalid. unexpected word '{word}' at offset {start}"
            ))),
        }
    }

    fn string(&mut self) -> DogeResult<String> {
        self.pos += 1; // consume opening '"'
        let mut s = String::new();
        loop {
            match self.peek() {
                None => return Err(self.error("unterminated string")),
                Some('"') => {
                    self.pos += 1;
                    return Ok(s);
                }
                Some('\\') => {
                    self.pos += 1;
                    self.escape(&mut s)?;
                }
                Some(c) if (c as u32) < 0x20 => {
                    return Err(self.error("control character in a string"))
                }
                Some(c) => {
                    s.push(c);
                    self.pos += 1;
                }
            }
        }
    }

    fn escape(&mut self, s: &mut String) -> DogeResult<()> {
        match self.peek() {
            Some('"') => s.push('"'),
            Some('\\') => s.push('\\'),
            Some('/') => s.push('/'),
            Some('b') => s.push('\u{08}'),
            Some('f') => s.push('\u{0c}'),
            Some('n') => s.push('\n'),
            Some('r') => s.push('\r'),
            Some('t') => s.push('\t'),
            Some('u') => {
                self.pos += 1;
                return self.unicode_escape(s);
            }
            _ => return Err(self.error("invalid escape")),
        }
        self.pos += 1;
        Ok(())
    }

    /// `\uOOOOOO`: six octal digits naming one code point. The leading `\u` is
    /// already consumed.
    fn unicode_escape(&mut self, s: &mut String) -> DogeResult<()> {
        let mut cp = 0u32;
        for _ in 0..6 {
            match self.peek().and_then(|c| c.to_digit(8)) {
                Some(d) => {
                    cp = cp * 8 + d;
                    self.pos += 1;
                }
                None => return Err(self.error("expected six octal digits after \\u")),
            }
        }
        match char::from_u32(cp) {
            Some(c) => {
                s.push(c);
                Ok(())
            }
            None => Err(self.error("invalid code point in a \\u escape")),
        }
    }

    /// Octal digits, an optional `.`-fraction, and an optional `very`/`VERY`
    /// exponent (× 8^n). Without a fraction or exponent it is an Int; otherwise a
    /// Float.
    fn number(&mut self) -> DogeResult<Tok> {
        let neg = self.peek() == Some('-');
        if neg {
            self.pos += 1;
        }
        let mut int_digits = Vec::new();
        self.octal_digits(&mut int_digits);
        if int_digits.is_empty() {
            return Err(self.error("expected an octal digit"));
        }
        if matches!(self.peek(), Some('8' | '9')) {
            return Err(self.error("not an octal digit (DSON numbers are base 8)"));
        }

        let mut is_float = false;
        let mut frac_digits = Vec::new();
        if self.peek() == Some('.') && matches!(self.peek_at(1), Some('0'..='7')) {
            is_float = true;
            self.pos += 1; // consume '.'
            self.octal_digits(&mut frac_digits);
        }

        let mut exponent = 0i64;
        if self.starts_with("very") || self.starts_with("VERY") {
            is_float = true;
            self.pos += 4;
            let esign = match self.peek() {
                Some('+') => {
                    self.pos += 1;
                    1
                }
                Some('-') => {
                    self.pos += 1;
                    -1
                }
                _ => 1,
            };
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
            exponent = esign * magnitude;
        }

        if !is_float {
            return Ok(Tok::Num(Value::Int(octal_to_bigint(&int_digits, neg)?)));
        }
        Ok(Tok::Num(Value::Float(octal_to_f64(
            &int_digits,
            &frac_digits,
            exponent,
            neg,
        ))))
    }

    fn octal_digits(&mut self, out: &mut Vec<u32>) {
        while let Some(c) = self.peek() {
            match c.to_digit(8) {
                Some(d) => {
                    out.push(d);
                    self.pos += 1;
                }
                None => break,
            }
        }
    }
}

fn octal_to_bigint(digits: &[u32], neg: bool) -> DogeResult<BigInt> {
    check_int_bits(
        digits.len() as u128 * u128::from(8u32.ilog2()),
        "dson.parse: a number in this DSON",
        "store it as a string instead",
    )?;
    let magnitude = digits.iter().fold(BigInt::from(0), |acc, &d| acc * 8 + d);
    Ok(if neg { -magnitude } else { magnitude })
}

/// Digits past this only shift the scale: they lie far below a Float's precision,
/// and folding them in would overflow the mantissa to infinity.
const MANTISSA_CAP: f64 = 1e300;

/// 8^300 stays inside the Float range in both directions, so each scaling step is
/// exact until the true result leaves that range.
const SCALE_STEP: i64 = 300;

/// The value is `mantissa × 8^scale`. An exponent past any Float gives infinity or
/// zero, the same as `json.parse("1e999")`.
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
        scale -= step;
    }
    if neg {
        -value
    } else {
        value
    }
}

struct Parser {
    toks: Vec<Tok>,
    offs: Vec<usize>,
    end: usize,
    pos: usize,
}

impl Parser {
    fn error(&self, what: &str) -> DogeError {
        let off = self.offs.get(self.pos).copied().unwrap_or(self.end);
        DogeError::value_error(format!("dson.parse: much invalid. {what} at offset {off}"))
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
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
                self.pos += 1;
                Ok(Value::str(s))
            }
            Some(Tok::Num(v)) => {
                let v = v.clone();
                self.pos += 1;
                Ok(v)
            }
            Some(Tok::Yes) => {
                self.pos += 1;
                Ok(Value::Bool(true))
            }
            Some(Tok::No) => {
                self.pos += 1;
                Ok(Value::Bool(false))
            }
            Some(Tok::Empty) => {
                self.pos += 1;
                Ok(Value::None)
            }
            _ => Err(self.error("expected a value")),
        }
    }

    fn object(&mut self, depth: usize) -> DogeResult {
        self.pos += 1; // consume 'such'
        let mut map = OrderedMap::new();
        if matches!(self.peek(), Some(Tok::Wow)) {
            self.pos += 1;
            return Ok(Value::dict(map));
        }
        loop {
            let key = match self.peek() {
                Some(Tok::Str(s)) => {
                    let s = s.clone();
                    self.pos += 1;
                    s
                }
                _ => return Err(self.error("expected a string key")),
            };
            if !matches!(self.peek(), Some(Tok::Is)) {
                return Err(self.error("expected 'is'"));
            }
            self.pos += 1;
            let val = self.value(depth + 1)?;
            map.insert(key, val);
            match self.peek() {
                Some(Tok::Sep) => self.pos += 1,
                Some(Tok::Wow) => {
                    self.pos += 1;
                    return Ok(Value::dict(map));
                }
                _ => return Err(self.error("expected a separator or 'wow'")),
            }
        }
    }

    fn array(&mut self, depth: usize) -> DogeResult {
        self.pos += 1; // consume 'so'
        let mut items = Vec::new();
        if matches!(self.peek(), Some(Tok::Many)) {
            self.pos += 1;
            return Ok(Value::list(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            match self.peek() {
                Some(Tok::And | Tok::Also) => self.pos += 1,
                Some(Tok::Many) => {
                    self.pos += 1;
                    return Ok(Value::list(items));
                }
                _ => return Err(self.error("expected 'and', 'also', or 'many'")),
            }
        }
    }
}
