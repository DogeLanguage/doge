use std::cell::RefCell;
use std::fmt::Write as _;
use std::io;

use bigdecimal::{BigDecimal, RoundingMode, ToPrimitive};

use crate::args::{finite_float, float_to_int, needs};
use crate::display::{brief, brief_int};
use crate::error::{DogeError, DogeResult};
use crate::functions::Engine;
use crate::ops::{check_decimal_digits, check_int_bits, decimal_digits, decimal_text_bits};
use crate::value::int_text::{parse_int_text, underscores_between_digits};
use crate::value::{Range, Str, Value};

const INT_TEXT_HINT: &str = "use fewer digits";
const DECIMAL_HINT: &str = "use fewer digits or a smaller exponent";

/// Evaluates to `none`, so `bark` can sit anywhere an expression is expected.
pub fn bark(v: &Value) -> DogeResult {
    crate::stdout::print(format_args!("{v}"), true)?;
    Ok(Value::None)
}

/// Reads one line for `gib`, given its prompt: `Ok(None)` at end of input.
pub type LineReader = Box<dyn FnMut(&str) -> io::Result<Option<String>>>;

thread_local! {
    static LINE_READER: RefCell<Option<LineReader>> = const { RefCell::new(None) };
}

/// Routes `gib` on this thread through `reader` (the REPL's line editor, which
/// owns the terminal while a session runs), or back to stdin with `None`.
/// Returns the reader it replaces.
pub fn set_line_reader(reader: Option<LineReader>) -> Option<LineReader> {
    LINE_READER.with(|slot| std::mem::replace(&mut *slot.borrow_mut(), reader))
}

/// The prompt is written without a newline, and everything printed so far is
/// flushed before reading. The trailing newline is stripped; end of input is
/// `none`.
pub fn gib(prompt: Option<&Value>) -> DogeResult {
    let prompt = match prompt {
        None => "",
        Some(Value::Str(s)) => s.as_str(),
        Some(p) => return Err(needs("gib", "a Str prompt", p)),
    };
    let read = LINE_READER.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map(|reader| crate::stdout::flush_stdout().map(|()| reader(prompt)))
    });
    let read = match read {
        Some(read) => read?,
        None => read_stdin_line(prompt)?,
    };
    crate::interrupt::check_interrupt()?;
    match read {
        Ok(None) => Ok(Value::None),
        Ok(Some(line)) => {
            let line = line.strip_suffix('\n').unwrap_or(&line);
            let line = line.strip_suffix('\r').unwrap_or(line);
            Ok(Value::str(line))
        }
        Err(err) => Err(DogeError::io_error(format!(
            "could not read input: {}",
            crate::error::os_problem(&err)
        ))),
    }
}

fn read_stdin_line(prompt: &str) -> DogeResult<io::Result<Option<String>>> {
    if !prompt.is_empty() {
        crate::stdout::print(format_args!("{prompt}"), false)?;
    }
    crate::stdout::flush_stdout()?;
    let mut line = String::new();
    Ok(match io::stdin().read_line(&mut line) {
        Ok(0) => Ok(None),
        Ok(_) => Ok(Some(line)),
        Err(err) => Err(err),
    })
}

/// Characters for a Str, bytes for a Bytes.
pub fn len(v: &Value) -> DogeResult {
    match v {
        Value::Str(s) => Ok(Value::int(s.char_len())),
        Value::Bytes(b) => Ok(Value::int(b.len())),
        Value::List(items) => Ok(Value::int(items.borrow().len())),
        Value::Dict(entries) => Ok(Value::int(entries.borrow().len())),
        Value::Set(elements) => Ok(Value::int(elements.borrow().len())),
        Value::Range(range) => Ok(Value::int(range.len())),
        _ => Err(crate::error::DogeError::type_error(format!(
            "cannot take the len of {}",
            v.describe()
        ))),
    }
}

/// `set()` is empty; `set(items)` takes anything a `for` loop walks.
pub fn to_set(items: Option<&Value>) -> DogeResult {
    match items {
        None => Value::set_from_items(Vec::new()),
        Some(items) => Value::set_from_items(crate::ops::iter_arg("set", items.clone())?),
    }
}

pub fn to_str(v: &Value) -> Value {
    match v {
        Value::Str(_) => v.clone(),
        other => Value::str(other.to_string()),
    }
}

/// String interpolation: each part shows as `bark` would print it.
pub fn interp(parts: &[Value]) -> Value {
    let mut out = String::new();
    for part in parts {
        match part {
            Value::Str(s) => out.push_str(s),
            other => {
                let _ = write!(out, "{other}");
            }
        }
    }
    Value::str(out)
}

/// Floats and Decimals truncate toward zero. A Str reads as a whole number,
/// with `_` allowed between digits; with a `base` (2 to 36) its digits are in that
/// base, written without a `0x`-style prefix. A non-numeric Str or a
/// NaN is a catchable `ValueError`, an infinity an `Overflow`; other non-numbers
/// are a `TypeError`.
pub fn to_int(v: &Value, base: &Value) -> DogeResult {
    let radix = match base {
        Value::None => None,
        Value::Int(b) => match b.small().filter(|b| (MIN_RADIX..=MAX_RADIX).contains(b)) {
            Some(b) => Some(b as u32),
            None => {
                return Err(DogeError::value_error(format!(
                    "int needs a base from {MIN_RADIX} to {MAX_RADIX}, got {}",
                    brief_int(b)
                )))
            }
        },
        other => return Err(needs("int", "an Int base", other)),
    };
    match (v, radix) {
        (Value::Str(s), Some(radix)) => str_to_int(s, radix),
        (Value::Str(s), None) => str_to_int(s, 10),
        (other, Some(_)) => Err(needs("int with a base", "a Str of digits", other)),
        (Value::Int(_), None) => Ok(v.clone()),
        (Value::Float(f), None) => float_to_int(None, *f).map(Value::Int),
        (Value::Decimal(d), None) => {
            let (digits, _) = d
                .with_scale_round(0, RoundingMode::Down)
                .into_bigint_and_exponent();
            Ok(Value::int(digits))
        }
        (Value::Bool(b), None) => Ok(Value::int(i64::from(*b))),
        (_, None) => Err(DogeError::type_error(format!(
            "cannot turn {} into an Int",
            v.describe()
        ))),
    }
}

const MIN_RADIX: i64 = 2;
const MAX_RADIX: i64 = 36;

/// A `0x`, `0o`, or `0b` prefix is not part of the digits: the base says
/// which digits they are, so the prefix's own error names it.
fn str_to_int(s: &Str, radix: u32) -> DogeResult {
    let text = s.trim();
    let bits = if radix == 10 {
        decimal_text_bits(text.len())
    } else {
        let digit_bits = u32::BITS.saturating_sub(radix.saturating_sub(1).leading_zeros());
        (text.len() as u128).saturating_mul(u128::from(digit_bits))
    };
    check_int_bits(bits, "int() of this Str", INT_TEXT_HINT)?;
    parse_int_text(text, radix).map(Value::int).ok_or_else(|| {
        let in_base = if radix == 10 {
            String::new()
        } else {
            format!(" in base {radix}")
        };
        let generic = || DogeError::value_error(format!("cannot turn {s:?} into an Int{in_base}"));
        match radix_prefixed(text) {
            Some((prefix, named, digits)) if named == radix => DogeError::value_error(format!(
                "{s:?} is not a base-{radix} number (drop the {prefix} prefix)"
            ))
            .with_hint(format!("int(\"{digits}\", {radix})")),
            Some((_, named, digits)) => generic().with_hint(format!(
                "for a base-{named} number, write int(\"{digits}\", {named})"
            )),
            None => generic(),
        }
    })
}

/// `text` split into a `0x`, `0o`, or `0b` prefix (in either case), the base
/// it names, and the rest with its sign, if it starts with one after the sign.
fn radix_prefixed(text: &str) -> Option<(&str, u32, String)> {
    let (sign, unsigned) = text.split_at(usize::from(text.starts_with(['-', '+'])));
    let (prefix, digits) = (unsigned.get(..2)?, unsigned.get(2..)?);
    let named = match prefix {
        "0x" | "0X" => 16,
        "0o" | "0O" => 8,
        "0b" | "0B" => 2,
        _ => return None,
    };
    Some((prefix, named, format!("{sign}{digits}")))
}

/// The text with its `_` separators removed, or `None` when one is not between
/// two digits.
fn without_separators(text: &str) -> Option<std::borrow::Cow<'_, str>> {
    if !text.contains('_') {
        return Some(std::borrow::Cow::Borrowed(text));
    }
    underscores_between_digits(text, |b| b.is_ascii_digit())
        .then(|| std::borrow::Cow::Owned(text.replace('_', "")))
}

/// A Decimal rounds to the nearest Float, and an Int or Decimal past the largest
/// Float is a catchable `Overflow`. A Str reads as IEEE 754 does: past the
/// largest Float it is infinity, and `"inf"` and `"nan"` spell those values; `_`
/// may sit between digits. A non-numeric Str is a catchable `ValueError`; other
/// non-numbers are a `TypeError`.
pub fn to_float(v: &Value) -> DogeResult {
    match v {
        Value::Int(n) => finite_float("float", v, n.to_f64()).map(Value::Float),
        Value::Float(f) => Ok(Value::Float(*f)),
        Value::Decimal(d) => finite_float("float", v, d.to_f64()).map(Value::Float),
        Value::Bool(b) => Ok(Value::Float(if *b { 1.0 } else { 0.0 })),
        Value::Str(s) => without_separators(s.trim())
            .and_then(|text| text.parse::<f64>().ok())
            .map(Value::Float)
            .ok_or_else(|| DogeError::value_error(format!("cannot turn {s:?} into a Float"))),
        _ => Err(crate::error::DogeError::type_error(format!(
            "cannot turn {} into a Float",
            v.describe()
        ))),
    }
}

/// A Float converts via its shortest decimal form, so `dec(0.1)` is exactly
/// `0.1`, not the binary noise a raw cast would carry; a Decimal is always
/// finite, so infinity is an `Overflow` and NaN a `ValueError`. A Str may have
/// `_` between digits. A non-numeric Str is a catchable `ValueError`; other
/// non-numbers are a `TypeError`.
pub fn to_decimal(v: &Value) -> DogeResult {
    match v {
        Value::Decimal(_) => Ok(v.clone()),
        Value::Int(n) => sized_decimal(n.to_decimal(), "dec() of this Int"),
        Value::Bool(b) => Ok(Value::decimal(BigDecimal::from(i64::from(*b)))),
        Value::Float(f) if f.is_nan() => {
            Err(DogeError::value_error("cannot turn NaN into a Decimal"))
        }
        Value::Float(f) if f.is_infinite() => Err(DogeError::overflow(format!(
            "cannot turn {} into a Decimal: a Decimal is always finite",
            brief(v)
        ))),
        Value::Float(f) => format!("{f}")
            .parse::<BigDecimal>()
            .map(Value::decimal)
            .map_err(|_| DogeError::value_error(format!("cannot turn {v} into a Decimal"))),
        Value::Str(s) => {
            let text = s.trim();
            check_decimal_digits(text.len() as u128, "dec() of this Str", DECIMAL_HINT)?;
            let d = without_separators(text)
                .and_then(|text| text.parse::<BigDecimal>().ok())
                .ok_or_else(|| {
                    DogeError::value_error(format!("cannot turn {s:?} into a Decimal"))
                })?;
            sized_decimal(d, "dec() of this Str")
        }
        _ => Err(DogeError::type_error(format!(
            "cannot turn {} into a Decimal",
            v.describe()
        ))),
    }
}

/// A catchable `Overflow` when writing `d` out in full would pass the size limit
/// (`dec("1e999999999")`).
fn sized_decimal(d: BigDecimal, what: &str) -> DogeResult {
    check_decimal_digits(decimal_digits(&d), what, DECIMAL_HINT)?;
    Ok(Value::decimal(d))
}

/// A Str is UTF-8 encoded; a List element outside `0..=255` is a catchable
/// `ValueError`.
pub fn to_bytes(v: &Value) -> DogeResult {
    match v {
        Value::Bytes(_) => Ok(v.clone()),
        Value::Str(s) => Ok(Value::bytes(s.as_bytes())),
        Value::List(items) => {
            let items = items.borrow();
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                match item {
                    Value::Int(n) => {
                        let byte = n.to_u8().ok_or_else(|| {
                            crate::error::DogeError::value_error(format!(
                                "bytes needs each Int in 0..=255, got {}",
                                brief_int(n)
                            ))
                        })?;
                        out.push(byte);
                    }
                    other => {
                        return Err(crate::error::DogeError::type_error(format!(
                            "bytes needs a List of Ints, got {} in the List",
                            other.describe()
                        )))
                    }
                }
            }
            Ok(Value::bytes(out))
        }
        _ => Err(crate::error::DogeError::type_error(format!(
            "cannot turn {} into Bytes",
            v.describe()
        ))),
    }
}

/// The one-character Str for code point `n`, the inverse of `Str.code`. A
/// surrogate or a number outside the Unicode range is a catchable `ValueError`.
pub fn to_char(v: &Value) -> DogeResult {
    let Value::Int(n) = v else {
        return Err(needs("char", "an Int code point", v));
    };
    if let Some(c) = n.to_u32().and_then(char::from_u32) {
        return Ok(Value::str(c));
    }
    let message = match n.to_u32() {
        Some(surrogate @ 0xD800..=0xDFFF) => {
            format!("char needs a Unicode character, but {surrogate} is a surrogate code point")
        }
        _ => format!(
            "char needs a code point from 0 to 1114111, got {}",
            brief_int(n)
        ),
    };
    Err(DogeError::value_error(message)
        .with_hint("use a code point from 0 to 1114111, outside the surrogates 55296 to 57343"))
}

/// Lazy: its Ints are made as they are walked, so no bound is too large to
/// hold. A bound or step past `i64` is a catchable `ValueError`, as is a zero
/// step. `range(n)` compiles to `range(0, n, 1)`.
pub fn range(start: &Value, stop: &Value, step: &Value) -> DogeResult {
    let start = range_part("bound", start)?;
    let stop = range_part("bound", stop)?;
    let step = range_part("step", step)?;
    Range::new(start, stop, step)
        .map(Value::range)
        .ok_or_else(|| {
            DogeError::value_error("range step cannot be zero")
                .with_hint("count up with a positive step, or down with a negative one")
        })
}

fn range_part(role: &str, v: &Value) -> DogeResult<i64> {
    match v {
        Value::Int(n) => n.to_i64().ok_or_else(|| {
            DogeError::value_error(format!("range {role} {} is too large", brief_int(n)))
        }),
        other => Err(needs("range", format_args!("an Int {role}"), other)),
    }
}

/// The type name as a Str, the one every error message uses; an object's is its
/// class name.
pub fn type_of(v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Str(Str::from(&*o.borrow().class_name)),
        other => Value::str(other.type_name()),
    }
}

/// Whether `v` is an object of class `class` or of a class inheriting from it.
/// Every other value is no class's instance.
pub fn isa(v: &Value, class: &Value, engine: &mut dyn Engine) -> DogeResult {
    let Value::Class(class) = class else {
        return Err(needs("isa", "a class as its second argument", class)
            .with_hint("for built-in types compare names: type(x) == \"Int\""));
    };
    Ok(Value::Bool(match v {
        Value::Object(o) => engine.inherits(o.borrow().class_id, class.fn_id),
        _ => false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::ops::values_equal;

    #[test]
    fn numbers_past_the_size_limit_are_refused_on_conversion() {
        let digits = Value::str("7".repeat(81_000_000));
        let err = to_int(&digits, &Value::None).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow);
        assert!(err
            .message
            .starts_with("int() of this Str would be larger than 32 MiB"));
        assert_eq!(to_decimal(&digits).unwrap_err().kind, ErrorKind::Overflow);
        let far = to_decimal(&Value::str("1e999999999")).unwrap_err();
        assert_eq!(far.kind, ErrorKind::Overflow);
        let tiny = to_decimal(&Value::str("1e-999999999")).unwrap_err();
        assert_eq!(tiny.kind, ErrorKind::Overflow);
        assert!(to_decimal(&Value::str("1e1000")).is_ok());
        assert_eq!(
            to_int(&Value::str("9".repeat(100_000)), &Value::None)
                .unwrap()
                .to_string()
                .len(),
            100_000
        );
    }

    #[test]
    fn range_is_lazy_so_no_bound_is_too_large_to_hold() {
        let one = Value::int(1);
        let huge = range(&Value::int(0), &Value::int(1i64 << 62), &one).unwrap();
        assert_eq!(len(&huge).unwrap().to_string(), (1i64 << 62).to_string());
        let widest = range(&Value::int(i64::MIN), &Value::int(i64::MAX), &one).unwrap();
        assert_eq!(
            widest.to_string(),
            format!("range({}, {})", i64::MIN, i64::MAX)
        );
        let err = range(&Value::int(0), &Value::int(3), &Value::int(0)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(err.message, "range step cannot be zero");
    }

    #[test]
    fn bark_returns_none() {
        assert!(matches!(bark(&Value::str("much hello")), Ok(Value::None)));
    }

    #[test]
    fn len_counts_characters_and_elements() {
        assert!(values_equal(
            &len(&Value::str("héllo")).unwrap(),
            &Value::int(5)
        ));
        assert!(values_equal(
            &len(&Value::list(vec![Value::int(1), Value::int(2)])).unwrap(),
            &Value::int(2)
        ));
        assert_eq!(len(&Value::int(3)).unwrap_err().kind, ErrorKind::TypeError);
    }

    #[test]
    fn interp_joins_display_forms() {
        let parts = [
            Value::str("age "),
            Value::int(7),
            Value::str(", "),
            Value::None,
        ];
        assert!(matches!(interp(&parts), Value::Str(s) if &*s == "age 7, none"));
        let nested = [Value::str("["), Value::str("hi"), Value::str("]")];
        assert!(matches!(interp(&nested), Value::Str(s) if &*s == "[hi]"));
        assert!(matches!(interp(&[]), Value::Str(s) if s.is_empty()));
    }

    #[test]
    fn conversions_round_trip() {
        assert!(matches!(to_str(&Value::int(7)), Value::Str(s) if &*s == "7"));
        assert!(values_equal(
            &to_int(&Value::Float(3.9), &Value::None).unwrap(),
            &Value::int(3)
        ));
        assert!(values_equal(
            &to_int(&Value::str(" 42 "), &Value::None).unwrap(),
            &Value::int(42)
        ));
        assert!(matches!(to_float(&Value::int(4)).unwrap(), Value::Float(f) if f == 4.0));
    }

    #[test]
    fn int_parses_arbitrary_precision_strings() {
        let big = "123456789012345678901234567890";
        let parsed = to_int(&Value::str(big), &Value::None).unwrap();
        assert_eq!(parsed.to_string(), big);
    }

    #[test]
    fn dec_is_exact_from_str_int_and_float() {
        assert_eq!(to_decimal(&Value::str("0.10")).unwrap().to_string(), "0.10");
        assert!(values_equal(
            &to_decimal(&Value::int(3)).unwrap(),
            &to_decimal(&Value::str("3")).unwrap()
        ));
        assert_eq!(to_decimal(&Value::Float(0.1)).unwrap().to_string(), "0.1");
        assert_eq!(
            to_decimal(&Value::str("nope")).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn int_truncates_a_decimal_toward_zero() {
        assert!(values_equal(
            &to_int(&to_decimal(&Value::str("3.9")).unwrap(), &Value::None).unwrap(),
            &Value::int(3)
        ));
        assert!(values_equal(
            &to_int(&to_decimal(&Value::str("-3.9")).unwrap(), &Value::None).unwrap(),
            &Value::int(-3)
        ));
    }

    #[test]
    fn bad_conversions_are_catchable_value_errors() {
        assert_eq!(
            to_int(&Value::str("dog"), &Value::None).unwrap_err().kind,
            ErrorKind::ValueError
        );
        assert_eq!(
            to_float(&Value::str("woof")).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn int_of_nan_is_a_value_error_and_of_infinity_an_overflow() {
        let err = to_int(&Value::Float(f64::NAN), &Value::None).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(err.message, "cannot turn NaN into an Int");
        let err = to_int(&Value::Float(f64::NEG_INFINITY), &Value::None).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow);
        assert_eq!(
            err.message,
            "cannot turn -inf into an Int: an Int is always finite"
        );
        assert!(values_equal(
            &to_int(&Value::Float(-(2f64.powi(70))), &Value::None).unwrap(),
            &Value::int(-num_bigint::BigInt::from(2).pow(70))
        ));
    }

    #[test]
    fn to_bytes_from_str_list_and_bytes() {
        assert!(matches!(
            to_bytes(&Value::str("é")).unwrap(),
            Value::Bytes(b) if b[..] == [0xc3, 0xa9]
        ));
        let from_list = to_bytes(&Value::list(vec![Value::int(104), Value::int(105)])).unwrap();
        assert!(matches!(from_list, Value::Bytes(b) if b[..] == [104, 105]));
        assert!(matches!(
            to_bytes(&Value::bytes([1, 2])).unwrap(),
            Value::Bytes(b) if b[..] == [1, 2]
        ));
    }

    #[test]
    fn to_bytes_rejects_out_of_range_and_wrong_types() {
        assert_eq!(
            to_bytes(&Value::list(vec![Value::int(256)]))
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
        assert_eq!(
            to_bytes(&Value::list(vec![Value::str("x")]))
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            to_bytes(&Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn to_char_is_the_inverse_of_code_and_rejects_non_characters() {
        assert_eq!(to_char(&Value::int(66)).unwrap().to_string(), "B");
        assert_eq!(to_char(&Value::int(0x1F415)).unwrap().to_string(), "🐕");
        let surrogate = to_char(&Value::int(55296)).unwrap_err();
        assert_eq!(surrogate.kind, ErrorKind::ValueError);
        assert_eq!(
            surrogate.message,
            "char needs a Unicode character, but 55296 is a surrogate code point"
        );
        for outside in [-1, 1_114_112] {
            assert_eq!(
                to_char(&Value::int(outside)).unwrap_err().kind,
                ErrorKind::ValueError
            );
        }
        assert_eq!(
            to_char(&Value::str("A")).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn len_counts_bytes_for_bytes() {
        assert!(values_equal(
            &len(&Value::bytes("héllo")).unwrap(),
            &Value::int(6)
        ));
    }

    #[test]
    fn range_walks_from_start_by_step() {
        let one = Value::int(1);
        let xs = range(&Value::int(2), &Value::int(5), &one).unwrap();
        assert_eq!(xs.to_string(), "range(2, 5)");
        assert!(values_equal(&len(&xs).unwrap(), &Value::int(3)));
        let stepped = range(&Value::int(0), &Value::int(10), &Value::int(3)).unwrap();
        assert_eq!(stepped.to_string(), "range(0, 10, 3)");
        let empty = range(&Value::int(5), &Value::int(2), &one).unwrap();
        assert!(values_equal(&len(&empty).unwrap(), &Value::int(0)));
    }

    #[test]
    fn range_rejects_float() {
        let one = Value::int(1);
        let err = range(&Value::int(0), &Value::Float(3.0), &one).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(err.message, "range needs an Int bound, got a Float");
        let err = range(&Value::int(0), &Value::int(3), &Value::Float(1.0)).unwrap_err();
        assert_eq!(err.message, "range needs an Int step, got a Float");
    }

    #[test]
    fn type_names_an_object_by_its_class() {
        assert_eq!(type_of(&Value::int(1)).to_string(), "Int");
        assert_eq!(type_of(&Value::object(0, "Shibe")).to_string(), "Shibe");
        assert_eq!(type_of(&Value::class(0, "Shibe")).to_string(), "Class");
    }

    #[test]
    fn float_of_a_number_past_the_largest_float_is_an_overflow() {
        let huge = Value::int(num_bigint::BigInt::from(10).pow(400));
        let err = to_float(&huge).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow);
        assert_eq!(
            err.message,
            "float needs a number a Float can hold, but this Int is past the largest Float (about 1.8e308)"
        );
        let huge_dec = to_decimal(&Value::str("-1e400")).unwrap();
        assert_eq!(to_float(&huge_dec).unwrap_err().kind, ErrorKind::Overflow);
    }

    #[test]
    fn a_huge_int_in_a_builtin_message_is_abbreviated() {
        let huge = num_bigint::BigInt::from(10).pow(400);
        let short = "1000000000…0000000000 (401 digits)";
        let err = to_bytes(&Value::list(vec![Value::int(-huge.clone())])).unwrap_err();
        assert_eq!(
            err.message,
            format!("bytes needs each Int in 0..=255, got -{short}")
        );
        let err = range(&Value::int(0), &Value::int(huge), &Value::int(1)).unwrap_err();
        assert_eq!(err.message, format!("range bound {short} is too large"));
    }

    #[test]
    fn float_of_a_str_rounds_like_ieee_754() {
        let float_of = |text: &str| match to_float(&Value::str(text)).unwrap() {
            Value::Float(f) => f,
            other => panic!("expected a Float, got {other:?}"),
        };
        assert_eq!(float_of(" -1e999 "), f64::NEG_INFINITY);
        assert_eq!(float_of("1e999"), f64::INFINITY);
        assert_eq!(float_of("1e-999"), 0.0);
        assert_eq!(float_of("1.7976931348623157e308"), f64::MAX);
        assert_eq!(float_of("inf"), f64::INFINITY);
        assert_eq!(float_of("-Infinity"), f64::NEG_INFINITY);
        assert_eq!(float_of("+INF"), f64::INFINITY);
        assert!(float_of("nan").is_nan());
        assert!(float_of("-NaN").is_nan());
    }
}
