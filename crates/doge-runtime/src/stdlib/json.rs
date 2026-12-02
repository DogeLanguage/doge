//! `json` — parse and emit JSON. `json.parse(text)` turns a JSON document into a
//! Doge value (object → Dict, array → List, the rest → Str/Int/Float/Bool/none —
//! or Decimal for non-integers under `{"numbers": "decimal"}`);
//! `json.emit(value)` turns one back into compact JSON text. Every malformed input
//! is a catchable `ValueError` with the offset it failed at, and a value that has
//! no JSON form (an object, function, socket, …) is a catchable `TypeError` —
//! neither ever panics.

use std::fmt::Write;

use bigdecimal::BigDecimal;
use num_bigint::BigInt;

use crate::error::{DogeError, DogeResult};
use crate::ops::{check_decimal_digits, check_int_bits, decimal_digits, decimal_text_bits};
use crate::ordered_map::OrderedMap;
use crate::stdlib::serialize::{escape_str, too_deep, unsupported, MAX_DEPTH};
use crate::stdlib::str_arg;
use crate::value::Value;

const NUMBER_WHAT: &str = "json.parse: a number in this JSON";
const NUMBER_HINT: &str = "store it as a JSON string instead";

/// `json.parse(text, opts)` — the value a JSON document denotes. Leading and
/// trailing whitespace is ignored; anything after the top-level value is an error.
/// `opts` is a Dict (or `none` for no options) whose only key, `"numbers"`, is
/// `"float"` (the default) or `"decimal"` — the latter reads every number with a
/// fraction or exponent as an exact Decimal, never passing through a Float.
pub fn json_parse(text: &Value, opts: &Value) -> DogeResult {
    let text = str_arg("json", "parse", text)?;
    let mut p = Parser {
        chars: text.chars().collect(),
        pos: 0,
        decimal_numbers: decimal_numbers(opts)?,
    };
    p.skip_ws();
    let value = p.value(0)?;
    p.skip_ws();
    if p.pos != p.chars.len() {
        return Err(p.error("expected end of input"));
    }
    Ok(value)
}

/// Whether `json.parse`'s options ask for non-integer numbers as Decimal. A
/// non-Dict `opts` or a non-Str `"numbers"` is a TypeError; an unknown key or
/// numbers mode is a ValueError.
fn decimal_numbers(opts: &Value) -> DogeResult<bool> {
    let entries = match opts {
        Value::None => return Ok(false),
        Value::Dict(entries) => entries.borrow(),
        other => {
            return Err(DogeError::type_error(format!(
                "json.parse options need a Dict, got {}",
                other.describe()
            )))
        }
    };
    let mut decimal = false;
    for (key, value) in entries.iter() {
        if key != "numbers" {
            return Err(DogeError::value_error(format!(
                "json.parse got an unknown option {key:?}, expected \"numbers\""
            )));
        }
        decimal = match value {
            Value::Str(mode) if &**mode == "float" => false,
            Value::Str(mode) if &**mode == "decimal" => true,
            Value::Str(mode) => {
                return Err(DogeError::value_error(format!(
                    "json.parse got an unknown numbers mode {mode:?}, expected \"float\" or \"decimal\""
                )))
            }
            other => {
                return Err(DogeError::type_error(format!(
                    "json.parse numbers option needs a Str, got {}",
                    other.describe()
                )))
            }
        };
    }
    Ok(decimal)
}

/// `json.emit(value)` — a compact JSON document (no insignificant whitespace) for
/// `value`. Dict/List/Str/Int/Float/Bool/none serialize; any other type, or a
/// non-finite Float (JSON has no NaN/infinity), is a catchable error.
pub fn json_emit(value: &Value) -> DogeResult {
    let mut out = String::new();
    emit(value, &mut out, 0)?;
    Ok(Value::str(out))
}

fn emit(value: &Value, out: &mut String, depth: usize) -> Result<(), DogeError> {
    if depth >= MAX_DEPTH {
        return Err(too_deep("json", "emit"));
    }
    match value {
        Value::None => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(n) => {
            let _ = write!(out, "{n}");
        }
        // A Decimal emits as a bare JSON number, preserving its exact digits.
        // JSON has no decimal type, so a plain `json.parse` reads it back as a
        // Float; `{"numbers": "decimal"}` reads it back exactly.
        Value::Decimal(d) => {
            let _ = write!(out, "{d}");
        }
        Value::Float(x) => {
            if !x.is_finite() {
                return Err(DogeError::value_error(
                    "json.emit cannot serialize a Float that is not finite",
                ));
            }
            // A whole-number Float keeps its decimal point so it re-parses as a
            // Float, matching how `bark` prints it (3.0, never 3).
            if x.fract() == 0.0 {
                let _ = write!(out, "{x:.1}");
            } else {
                let _ = write!(out, "{x}");
            }
        }
        Value::Str(s) => escape_str(s, out, |o, cp| {
            let _ = write!(o, "\\u{cp:04x}");
        }),
        Value::List(items) => {
            out.push('[');
            for (i, item) in items.borrow().iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                emit(item, out, depth + 1)?;
            }
            out.push(']');
        }
        Value::Dict(entries) => {
            out.push('{');
            for (i, (key, val)) in entries.borrow().iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                escape_str(key, out, |o, cp| {
                    let _ = write!(o, "\\u{cp:04x}");
                });
                out.push(':');
                emit(val, out, depth + 1)?;
            }
            out.push('}');
        }
        other => return Err(unsupported("json", other)),
    }
    Ok(())
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    decimal_numbers: bool,
}

impl Parser {
    fn error(&self, what: &str) -> DogeError {
        DogeError::value_error(format!(
            "json.parse: much invalid. {what} at offset {}",
            self.pos
        ))
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
    }

    fn value(&mut self, depth: usize) -> DogeResult {
        if depth >= MAX_DEPTH {
            return Err(too_deep("json", "parse"));
        }
        match self.peek() {
            Some('{') => self.object(depth),
            Some('[') => self.array(depth),
            Some('"') => Ok(Value::str(self.string()?)),
            Some('t') => self.keyword("true", Value::Bool(true)),
            Some('f') => self.keyword("false", Value::Bool(false)),
            Some('n') => self.keyword("null", Value::None),
            Some(c) if c == '-' || c.is_ascii_digit() => self.number(),
            Some(_) => Err(self.error("unexpected character")),
            None => Err(self.error("unexpected end of input")),
        }
    }

    fn keyword(&mut self, word: &str, value: Value) -> DogeResult {
        for expected in word.chars() {
            if self.peek() != Some(expected) {
                return Err(self.error("unexpected character"));
            }
            self.pos += 1;
        }
        Ok(value)
    }

    fn object(&mut self, depth: usize) -> DogeResult {
        self.pos += 1; // consume '{'
        let mut map = OrderedMap::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.pos += 1;
            return Ok(Value::dict(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some('"') {
                return Err(self.error("expected a string key"));
            }
            let key = self.string()?;
            self.skip_ws();
            if self.peek() != Some(':') {
                return Err(self.error("expected ':'"));
            }
            self.pos += 1;
            self.skip_ws();
            let val = self.value(depth + 1)?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some('}') => {
                    self.pos += 1;
                    return Ok(Value::dict(map));
                }
                _ => return Err(self.error("expected ',' or '}'")),
            }
        }
    }

    fn array(&mut self, depth: usize) -> DogeResult {
        self.pos += 1; // consume '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.pos += 1;
            return Ok(Value::list(items));
        }
        loop {
            self.skip_ws();
            items.push(self.value(depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some(']') => {
                    self.pos += 1;
                    return Ok(Value::list(items));
                }
                _ => return Err(self.error("expected ',' or ']'")),
            }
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

    /// A `\uXXXX` escape (the leading `\u` already consumed). A high surrogate is
    /// paired with a following `\uXXXX` low surrogate into one code point, so
    /// astral characters written as surrogate pairs decode correctly.
    fn unicode_escape(&mut self, s: &mut String) -> DogeResult<()> {
        let hi = self.hex4()?;
        let cp = if (0xd800..=0xdbff).contains(&hi) {
            if self.peek() != Some('\\') {
                return Err(self.error("lone surrogate in a \\u escape"));
            }
            self.pos += 1;
            if self.peek() != Some('u') {
                return Err(self.error("lone surrogate in a \\u escape"));
            }
            self.pos += 1;
            let lo = self.hex4()?;
            if !(0xdc00..=0xdfff).contains(&lo) {
                return Err(self.error("invalid low surrogate in a \\u escape"));
            }
            0x10000 + ((hi - 0xd800) << 10) + (lo - 0xdc00)
        } else if (0xdc00..=0xdfff).contains(&hi) {
            return Err(self.error("lone surrogate in a \\u escape"));
        } else {
            hi
        };
        match char::from_u32(cp) {
            Some(c) => {
                s.push(c);
                Ok(())
            }
            None => Err(self.error("invalid code point in a \\u escape")),
        }
    }

    fn hex4(&mut self) -> DogeResult<u32> {
        let mut value = 0u32;
        for _ in 0..4 {
            match self.peek().and_then(|c| c.to_digit(16)) {
                Some(d) => {
                    value = value * 16 + d;
                    self.pos += 1;
                }
                None => return Err(self.error("expected four hex digits after \\u")),
            }
        }
        Ok(value)
    }

    /// A JSON number. With neither a fraction nor an exponent it is an Int; with
    /// either, it is a Float, or an exact Decimal in decimal-numbers mode.
    fn number(&mut self) -> DogeResult {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.pos += 1;
        }
        self.digits()?;
        let mut is_float = false;
        if self.peek() == Some('.') {
            is_float = true;
            self.pos += 1;
            self.digits()?;
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.pos += 1;
            }
            self.digits()?;
        }
        let literal: String = self.chars[start..self.pos].iter().collect();
        if !is_float {
            check_int_bits(decimal_text_bits(literal.len()), NUMBER_WHAT, NUMBER_HINT)?;
            if let Ok(n) = literal.parse::<BigInt>() {
                return Ok(Value::Int(n));
            }
        }
        if self.decimal_numbers {
            check_decimal_digits(literal.len() as u128, NUMBER_WHAT, NUMBER_HINT)?;
            let d = literal
                .parse::<BigDecimal>()
                .map_err(|_| self.error("invalid number"))?;
            check_decimal_digits(decimal_digits(&d), NUMBER_WHAT, NUMBER_HINT)?;
            return Ok(Value::decimal(d));
        }
        match literal.parse::<f64>() {
            Ok(x) => Ok(Value::Float(x)),
            Err(_) => Err(self.error("invalid number")),
        }
    }

    fn digits(&mut self) -> DogeResult<()> {
        if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            return Err(self.error("expected a digit"));
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.pos += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::ops::values_equal;

    fn parse(text: &str) -> DogeResult {
        json_parse(&Value::str(text), &Value::None)
    }

    fn parse_with(text: &str, opts: &[(&str, Value)]) -> DogeResult {
        let mut map = OrderedMap::new();
        for (key, value) in opts {
            map.insert((*key).to_string(), value.clone());
        }
        json_parse(&Value::str(text), &Value::dict(map))
    }

    fn parse_decimal(text: &str) -> DogeResult {
        parse_with(text, &[("numbers", Value::str("decimal"))])
    }

    fn emit_str(v: &Value) -> String {
        match json_emit(v).unwrap() {
            Value::Str(s) => s.to_string(),
            other => panic!("expected a Str, got {other:?}"),
        }
    }

    #[test]
    fn scalars_parse_to_the_right_types() {
        assert!(matches!(parse("null").unwrap(), Value::None));
        assert!(matches!(parse("true").unwrap(), Value::Bool(true)));
        assert!(matches!(parse("false").unwrap(), Value::Bool(false)));
        assert!(values_equal(&parse("  42 ").unwrap(), &Value::int(42)));
        assert!(values_equal(&parse("-7").unwrap(), &Value::int(-7)));
        assert!(matches!(parse("\"wow\"").unwrap(), Value::Str(s) if &*s == "wow"));
    }

    #[test]
    fn a_fraction_or_exponent_is_a_float_but_a_bare_integer_is_an_int() {
        assert!(matches!(parse("3.5").unwrap(), Value::Float(x) if x == 3.5));
        assert!(matches!(parse("3.0").unwrap(), Value::Float(x) if x == 3.0));
        assert!(matches!(parse("1e2").unwrap(), Value::Float(x) if x == 100.0));
        assert!(values_equal(&parse("100").unwrap(), &Value::int(100)));
    }

    #[test]
    fn an_integer_past_i64_parses_exactly() {
        // 2^63 does not fit i64, but Int is arbitrary precision, so it parses
        // exactly rather than losing precision to a Float.
        let big = "9223372036854775808";
        assert_eq!(parse(big).unwrap().to_string(), big);
    }

    #[test]
    fn nested_structure_round_trips_through_emit() {
        let src = "{\"name\":\"kabosu\",\"tags\":[\"doge\",\"shibe\"],\"age\":7,\"good\":true,\"note\":null}";
        let value = parse(src).unwrap();
        assert_eq!(emit_str(&value), src);
    }

    #[test]
    fn a_surrogate_pair_decodes_to_one_astral_character() {
        // U+1F415 DOG, written as a UTF-16 surrogate pair.
        assert!(matches!(parse("\"\\ud83d\\udc15\"").unwrap(), Value::Str(s) if &*s == "🐕"));
    }

    #[test]
    fn a_duplicate_key_keeps_the_last_value() {
        assert_eq!(emit_str(&parse("{\"a\":1,\"a\":2}").unwrap()), "{\"a\":2}");
    }

    #[test]
    fn emit_escapes_quotes_and_control_characters() {
        assert_eq!(
            emit_str(&Value::str("a\"b\n\t\u{01}")),
            "\"a\\\"b\\n\\t\\u0001\""
        );
    }

    #[test]
    fn trailing_garbage_is_a_catchable_value_error() {
        assert_eq!(parse("[1, 2] wow").unwrap_err().kind, ErrorKind::ValueError);
    }

    #[test]
    fn deep_nesting_is_a_catchable_error_not_a_stack_overflow() {
        let deep = "[".repeat(MAX_DEPTH + 5);
        assert_eq!(parse(&deep).unwrap_err().kind, ErrorKind::ValueError);
    }

    #[test]
    fn a_non_finite_float_cannot_be_emitted() {
        assert_eq!(
            json_emit(&Value::Float(f64::NAN)).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn an_unsupported_type_is_a_catchable_type_error() {
        let f = Value::function(0, "greet", vec![]);
        assert_eq!(json_emit(&f).unwrap_err().kind, ErrorKind::TypeError);
    }

    #[test]
    fn a_non_str_argument_to_parse_is_a_type_error() {
        assert_eq!(
            json_parse(&Value::int(1), &Value::None).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn decimal_mode_reads_fractions_and_exponents_exactly() {
        assert!(
            matches!(parse_decimal("0.86215").unwrap(), Value::Decimal(d) if d.to_string() == "0.86215")
        );
        assert!(
            matches!(parse_decimal("2.50").unwrap(), Value::Decimal(d) if d.to_string() == "2.50")
        );
        assert!(
            matches!(parse_decimal("-1.5e-3").unwrap(), Value::Decimal(d) if d == "-0.0015".parse::<BigDecimal>().unwrap())
        );
    }

    #[test]
    fn a_number_past_the_size_limit_is_a_catchable_overflow() {
        let err = parse_decimal("[1e999999999]").unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow);
        assert!(err.message.ends_with("store it as a JSON string instead"));
        let digits = "1".repeat(81_000_000);
        assert_eq!(
            json_parse(&Value::str(digits), &Value::None)
                .unwrap_err()
                .kind,
            ErrorKind::Overflow
        );
    }

    #[test]
    fn decimal_mode_keeps_integers_as_int() {
        assert!(
            matches!(parse_decimal("[42]").unwrap(), Value::List(items) if matches!(items.borrow()[0], Value::Int(_)))
        );
    }

    #[test]
    fn decimal_mode_reaches_nested_numbers() {
        let value = parse_decimal("[{\"rate\":0.1}]").unwrap();
        assert_eq!(emit_str(&value), "[{\"rate\":0.1}]");
        let Value::List(items) = value else {
            panic!("expected a List");
        };
        let Value::Dict(entries) = &items.borrow()[0] else {
            panic!("expected a Dict");
        };
        assert!(matches!(
            entries.borrow().get("rate"),
            Some(Value::Decimal(_))
        ));
    }

    #[test]
    fn float_mode_is_the_explicit_default() {
        let value = parse_with("0.5", &[("numbers", Value::str("float"))]).unwrap();
        assert!(matches!(value, Value::Float(x) if x == 0.5));
    }

    #[test]
    fn bad_options_are_catchable() {
        let kind = |opts: &[(&str, Value)]| parse_with("1", opts).unwrap_err().kind;
        assert_eq!(
            kind(&[("numbers", Value::str("money"))]),
            ErrorKind::ValueError
        );
        assert_eq!(
            kind(&[("number", Value::str("decimal"))]),
            ErrorKind::ValueError
        );
        assert_eq!(kind(&[("numbers", Value::int(1))]), ErrorKind::TypeError);
        assert_eq!(
            json_parse(&Value::str("1"), &Value::int(1))
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
    }
}
