//! Malformed input is a catchable `ValueError` carrying the offset it failed at;
//! a value with no JSON form is a catchable `TypeError`.

use std::fmt::Write;

use bigdecimal::BigDecimal;

use crate::args::{needs, str_arg};
use crate::display::Quoted;
use crate::error::{DogeError, DogeResult};
use crate::ops::{check_decimal_digits, check_int_bits, decimal_digits, decimal_text_bits};
use crate::ordered_map::OrderedMap;
use crate::stdlib::serialize::{
    char_offset, escape_str, finite_number, text_key, too_deep, unsupported, StringScanner,
    MAX_DEPTH,
};
use crate::value::int_text::parse_int_text;
use crate::value::Value;

const NUMBER_WHAT: &str = "json.parse: a number in this JSON";
const NUMBER_HINT: &str = "store it as a JSON string instead";
const FLOAT_HINT: &str = "read it with {\"numbers\": \"decimal\"} or store it as a JSON string";

/// Anything after the top-level value is an error. `opts` is a Dict or `none`;
/// its only key, `"numbers"`, is `"float"` (the default) or `"decimal"`, which
/// reads every number with a fraction or exponent as an exact Decimal, never
/// passing through a Float.
pub fn json_parse(text: &Value, opts: &Value) -> DogeResult {
    let text = str_arg("json.parse", text)?;
    let mut p = Parser {
        text,
        pos: 0,
        decimal_numbers: decimal_numbers(opts)?,
    };
    p.skip_ws();
    let value = p.value(0)?;
    p.skip_ws();
    if p.pos != text.len() {
        return Err(p.error("expected end of input"));
    }
    Ok(value)
}

fn decimal_numbers(opts: &Value) -> DogeResult<bool> {
    let entries = match opts {
        Value::None => return Ok(false),
        Value::Dict(entries) => entries.borrow(),
        other => return Err(needs("json.parse", "a Dict for its options", other)),
    };
    let mut decimal = false;
    for (key, value) in entries.iter() {
        if key.as_text() != Some("numbers") {
            return Err(DogeError::value_error(format!(
                "json.parse got an unknown option {key}, expected \"numbers\""
            )));
        }
        decimal = match value {
            Value::Str(mode) if &**mode == "float" => false,
            Value::Str(mode) if &**mode == "decimal" => true,
            Value::Str(mode) => {
                return Err(DogeError::value_error(format!(
                    "json.parse got an unknown numbers mode {}, expected \"float\" or \"decimal\"",
                    Quoted(mode)
                )))
            }
            other => return Err(needs("json.parse numbers option", "a Str", other)),
        };
    }
    Ok(decimal)
}

/// Compact, with no insignificant whitespace. A non-finite Float is a catchable
/// error: JSON has no NaN or infinity.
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
        // JSON has no decimal type: a plain `json.parse` reads this back as a
        // Float, `{"numbers": "decimal"}` exactly.
        Value::Decimal(d) => {
            let _ = crate::display::write_decimal(out, d);
        }
        Value::Float(x) => {
            if !x.is_finite() {
                return Err(DogeError::value_error(
                    "json.emit cannot serialize a Float that is not finite",
                ));
            }
            // As `bark` prints it, which always re-parses as a Float: a point
            // or an exponent (3.0, never 3; 1e300).
            let _ = write!(out, "{value}");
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
                emit(item, out, depth.saturating_add(1))?;
            }
            out.push(']');
        }
        Value::Dict(entries) => {
            out.push('{');
            for (i, (key, val)) in entries.borrow().iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                escape_str(text_key("json", key)?, out, |o, cp| {
                    let _ = write!(o, "\\u{cp:04x}");
                });
                out.push(':');
                emit(val, out, depth.saturating_add(1))?;
            }
            out.push('}');
        }
        other => return Err(unsupported("json", other)),
    }
    Ok(())
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    decimal_numbers: bool,
}

impl StringScanner for Parser<'_> {
    const MODULE: &'static str = "json";

    fn text(&self) -> &str {
        self.text
    }

    fn offset(&self) -> usize {
        self.pos
    }

    fn seek(&mut self, offset: usize) {
        self.pos = offset;
    }

    /// A high surrogate pairs with the following `\uXXXX` low surrogate into one
    /// code point.
    fn unicode_code_point(&mut self) -> DogeResult<u32> {
        let hi = self.hex4()?;
        if (0xd800..=0xdbff).contains(&hi) {
            if self.peek() != Some(b'\\') {
                return Err(self.error("lone surrogate in a \\u escape"));
            }
            self.advance();
            if self.peek() != Some(b'u') {
                return Err(self.error("lone surrogate in a \\u escape"));
            }
            self.advance();
            let lo = self.hex4()?;
            surrogate_pair(hi, lo)
                .ok_or_else(|| self.error("invalid low surrogate in a \\u escape"))
        } else if (0xdc00..=0xdfff).contains(&hi) {
            Err(self.error("lone surrogate in a \\u escape"))
        } else {
            Ok(hi)
        }
    }
}

/// The code point a UTF-16 surrogate pair encodes, or `None` when `lo` is not a
/// low surrogate.
fn surrogate_pair(hi: u32, lo: u32) -> Option<u32> {
    let units = [u16::try_from(hi).ok()?, u16::try_from(lo).ok()?];
    char::decode_utf16(units).next()?.ok().map(u32::from)
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.advance();
        }
    }

    fn value(&mut self, depth: usize) -> DogeResult {
        if depth >= MAX_DEPTH {
            return Err(too_deep("json", "parse"));
        }
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => Ok(Value::str(self.string()?)),
            Some(b't') => self.keyword("true", Value::Bool(true)),
            Some(b'f') => self.keyword("false", Value::Bool(false)),
            Some(b'n') => self.keyword("null", Value::None),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            Some(_) => Err(self.error("unexpected character")),
            None => Err(self.error("unexpected end of input")),
        }
    }

    fn keyword(&mut self, word: &str, value: Value) -> DogeResult {
        for &expected in word.as_bytes() {
            if self.peek() != Some(expected) {
                return Err(self.error("unexpected character"));
            }
            self.advance();
        }
        Ok(value)
    }

    fn object(&mut self, depth: usize) -> DogeResult {
        self.advance();
        let mut map = OrderedMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.advance();
            return Ok(Value::dict(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected a string key"));
            }
            let key = self.string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(self.error("expected ':'"));
            }
            self.advance();
            self.skip_ws();
            let val = self.value(depth.saturating_add(1))?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.advance(),
                Some(b'}') => {
                    self.advance();
                    return Ok(Value::dict(map));
                }
                _ => return Err(self.error("expected ',' or '}'")),
            }
        }
    }

    fn array(&mut self, depth: usize) -> DogeResult {
        self.advance();
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.advance();
            return Ok(Value::list(items));
        }
        loop {
            self.skip_ws();
            items.push(self.value(depth.saturating_add(1))?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.advance(),
                Some(b']') => {
                    self.advance();
                    return Ok(Value::list(items));
                }
                _ => return Err(self.error("expected ',' or ']'")),
            }
        }
    }

    fn hex4(&mut self) -> DogeResult<u32> {
        let mut value = 0u32;
        for _ in 0..4 {
            match self.peek().and_then(|c| char::from(c).to_digit(16)) {
                Some(d) => {
                    value = (value << 4) | d;
                    self.advance();
                }
                None => return Err(self.error("expected four hex digits after \\u")),
            }
        }
        Ok(value)
    }

    /// With neither a fraction nor an exponent it is an Int; otherwise a Float, or
    /// an exact Decimal in decimal-numbers mode.
    fn number(&mut self) -> DogeResult {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.advance();
        }
        let leading = self.pos;
        self.digits()?;
        if self.text.as_bytes().get(leading) == Some(&b'0') && self.pos > leading.saturating_add(1)
        {
            self.pos = leading;
            return Err(self
                .error("a number cannot start with 0 unless it is 0 (JSON has no leading zeros)"));
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.advance();
            self.digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.advance();
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.advance();
            }
            self.digits()?;
        }
        let literal = self.since(start);
        if !is_float {
            check_int_bits(decimal_text_bits(literal.len()), NUMBER_WHAT, NUMBER_HINT)?;
            if let Some(n) = parse_int_text(literal, 10) {
                return Ok(Value::int(n));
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
            Ok(x) => finite_number(
                "json",
                literal,
                char_offset(self.text, start),
                x,
                FLOAT_HINT,
            ),
            Err(_) => Err(self.error("invalid number")),
        }
    }

    fn digits(&mut self) -> DogeResult<()> {
        if !matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            return Err(self.error("expected a digit"));
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.advance();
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

    /// Cases in the spirit of JSONTestSuite's `y_` (must accept) files.
    #[test]
    fn accepts_every_rfc_8259_form() {
        for text in [
            "0",
            "-0",
            "-0.0",
            "0e1",
            "0.5",
            "10",
            "1E22",
            "1e-2",
            "1E+2",
            "[]",
            "{}",
            " [ 1 , 2 ] ",
            "\"\\u00e9\\ud834\\udd1e\\/\\b\\f\\n\\r\\t\"",
            "\"\u{7f}\u{ffff}é\"",
            "{\"a\":[{\"b\":null}]}",
            "\"\\u0000\"",
        ] {
            assert!(parse(text).is_ok(), "should accept {text:?}");
        }
    }

    /// Cases in the spirit of JSONTestSuite's `n_` (must reject) files.
    #[test]
    fn rejects_what_rfc_8259_forbids() {
        for text in [
            "01",
            "-01",
            "00",
            "-012.5",
            "012e3",
            "+1",
            ".5",
            "1.",
            "2.e3",
            "0.e1",
            "1e",
            "- 1",
            "0x1",
            "NaN",
            "Infinity",
            "[1,]",
            "{,}",
            "{\"a\" 1}",
            "{a:1}",
            "[1 2]",
            "\"\t\"",
            "\"\\'\"",
            "\"\\ud800\"",
            "\"\\udc00\"",
            "[\u{c}]",
            "\u{feff}{}",
            "tru",
            "[",
            "\"abc",
            "",
            "1 2",
        ] {
            let err = parse(text).unwrap_err();
            assert_eq!(err.kind, ErrorKind::ValueError, "{text:?}: {}", err.message);
        }
    }

    #[test]
    fn a_leading_zero_and_its_offset_are_named() {
        assert_eq!(
            parse("[1, 007]").unwrap_err().message,
            "json.parse: much invalid. a number cannot start with 0 unless it is 0 (JSON has no leading zeros) at offset 4"
        );
    }

    #[test]
    fn error_offsets_count_characters_not_bytes() {
        assert_eq!(
            parse("[\"héllo wörld\", x]").unwrap_err().message,
            "json.parse: much invalid. unexpected character at offset 16"
        );
        assert_eq!(
            parse("\"日本").unwrap_err().message,
            "json.parse: much invalid. unterminated string at offset 3"
        );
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
    fn a_float_emits_as_bark_prints_it_and_parses_back_exactly() {
        for (x, text) in [
            (3.0, "3.0"),
            (-0.0, "-0.0"),
            (1e300, "1e300"),
            (2f64.powi(60), "1.152921504606847e18"),
            (-2.5e-7, "-2.5e-7"),
            (f64::from_bits(1), "5e-324"),
        ] {
            assert_eq!(emit_str(&Value::Float(x)), text);
            assert!(matches!(parse(text).unwrap(), Value::Float(y) if y.to_bits() == x.to_bits()));
        }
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
            matches!(parse_decimal("-1.5e-3").unwrap(), Value::Decimal(d) if *d == "-0.0015".parse::<BigDecimal>().unwrap())
        );
    }

    #[test]
    fn a_number_past_the_largest_float_is_an_overflow_never_infinity() {
        let err = parse("[1, -1e999]").unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow);
        assert_eq!(
            err.message,
            "json.parse: the number -1e999 at offset 4 is past the largest Float (about 1.8e308)"
        );
        assert_eq!(err.hint(), Some(FLOAT_HINT));
        assert_eq!(parse("1e999").unwrap_err().kind, ErrorKind::Overflow);
        assert!(matches!(parse("1e-999").unwrap(), Value::Float(x) if x == 0.0));
        assert!(matches!(parse_decimal("1e999").unwrap(), Value::Decimal(_)));
    }

    #[test]
    fn a_number_past_the_size_limit_is_a_catchable_overflow() {
        let err = parse_decimal("[1e999999999]").unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow);
        assert_eq!(err.hint(), Some(NUMBER_HINT));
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
            entries.borrow().get_str("rate"),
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
        let err = json_parse(&Value::str("1"), &Value::int(1)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(
            err.message,
            "json.parse needs a Dict for its options, got an Int"
        );
    }
}
