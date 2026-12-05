use std::collections::HashSet;
use std::fmt::{self, Write as _};
use std::ops::Range;
use std::rc::Rc;

use crate::error::{DogeError, DogeResult};
use crate::functions::Engine;
use crate::ordered_map::KeySet;
use crate::value::{Int, Key, Shared, Value};

/// An instance shows its class (`<method Shibe.speak>`), a collection its type
/// (`<method List.append>`).
fn receiver_label(v: &Value) -> String {
    match v {
        Value::Object(o) => o.borrow().class_name.to_string(),
        other => other.type_name().to_string(),
    }
}

/// Printable ASCII literally (with `"` and `\` escaped), every other byte as
/// `\xNN`, so any bytes render without decoding.
fn bytes_repr(bytes: &[u8]) -> String {
    let mut out = String::from("b\"");
    for &byte in bytes {
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7e => out.push(byte as char),
            _ => out.push_str(&format!("\\x{byte:02x}")),
        }
    }
    out.push('"');
    out
}

/// The magnitudes a Float prints in plain notation: decimal exponents -4 to 15.
const PLAIN_FLOATS: Range<f64> = 1e-4..1e16;

/// The shortest digits that read back as the same Float. Outside
/// [`PLAIN_FLOATS`] that is scientific notation (`1e300`, `-2.5e-7`); inside
/// it a whole number keeps a `.0` so it stays distinct from an Int.
fn write_float(f: &mut fmt::Formatter<'_>, x: f64) -> fmt::Result {
    if !x.is_finite() {
        write!(f, "{x}")
    } else if x != 0.0 && !PLAIN_FLOATS.contains(&x.abs()) {
        write!(f, "{x:e}")
    } else if x.fract() == 0.0 {
        write!(f, "{x:.1}")
    } else {
        write!(f, "{x}")
    }
}

/// The lowest exponent of its first digit at which a Decimal with fraction
/// digits prints plain; below it, leading zeros would swamp the digits.
const PLAIN_DECIMAL_FLOOR: i64 = -6;

/// A Decimal held to a power of ten (`dec("1e30")`) prints plain while its
/// first digit's exponent is below this, the bound a Float prints plain to.
const PLAIN_DECIMAL_CEILING: i64 = 16;

/// A Decimal in plain digits at its own scale, every fraction digit kept
/// (`0.10`, `0.00`). Far from 1 (see the bounds above) it is scientific notation
/// in a Float's style, every digit kept: `1e-7`, `1.50e-7`, `1.5e30`.
pub(crate) fn write_decimal(out: &mut impl fmt::Write, d: &bigdecimal::BigDecimal) -> fmt::Result {
    let (unscaled, scale) = d.as_bigint_and_exponent();
    let digits = unscaled.magnitude().to_string();
    let sign = if unscaled.sign() == num_bigint::Sign::Minus {
        "-"
    } else {
        ""
    };
    let count = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    let exponent = count.saturating_sub(1).saturating_sub(scale);
    let plain = if scale >= 0 {
        exponent >= PLAIN_DECIMAL_FLOOR
    } else {
        exponent < PLAIN_DECIMAL_CEILING
    };
    if !plain {
        let (first, rest) = digits.split_at_checked(1).unwrap_or((&digits, ""));
        let point = if rest.is_empty() { "" } else { "." };
        return write!(out, "{sign}{first}{point}{rest}e{exponent}");
    }
    let fraction = usize::try_from(scale).unwrap_or(0);
    if unscaled.sign() == num_bigint::Sign::NoSign && scale <= 0 {
        return out.write_char('0');
    }
    if fraction == 0 {
        let zeros = usize::try_from(scale.saturating_neg()).unwrap_or(0);
        return write!(out, "{sign}{digits}{}", "0".repeat(zeros));
    }
    let padded = format!("{digits:0>width$}", width = fraction.saturating_add(1));
    let (whole, after) = padded
        .split_at_checked(padded.len().saturating_sub(fraction))
        .unwrap_or((&padded, ""));
    write!(out, "{sign}{whole}.{after}")
}

/// A value in the form that reads back as a Doge literal where one exists: a Str
/// quoted and escaped, an `Error` as `<Class: message>`, anything else as it
/// prints. The REPL echoes this form, and
/// a container shows its items in it.
pub struct Repr<'a>(&'a Value);

impl Value {
    pub fn repr(&self) -> Repr<'_> {
        Repr(self)
    }
}

impl fmt::Display for Repr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Value::Str(s) => write_str_repr(f, s),
            Value::Object(o) => {
                let data = o.borrow();
                match &data.error {
                    Some(state) => write!(f, "<{}: {}>", data.class_name, state.message),
                    None => write!(f, "<{}>", data.class_name),
                }
            }
            other => write!(f, "{other}"),
        }
    }
}

/// A Str as a literal: `"`, `\` and `{` (which would open an interpolation hole)
/// are escaped, as are control characters and any other character a terminal
/// would not show, so the text reads back as the same Str.
fn write_str_repr(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    f.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '{' => f.write_str("\\{")?,
            '\n' => f.write_str("\\n")?,
            '\t' => f.write_str("\\t")?,
            '\r' => f.write_str("\\r")?,
            '\0' => f.write_str("\\0")?,
            c if c.is_ascii_control() => write!(f, "\\x{:02x}", c as u32)?,
            c if c.is_ascii() => f.write_char(c)?,
            c => write_non_ascii(f, c)?,
        }
    }
    f.write_char('"')
}

/// Rust's own printable table decides: an unprintable character (a C1 control, a
/// format character such as U+200B, a line separator) becomes `\u{…}`, which is
/// also Doge's escape. The leading space keeps a combining mark literal, as it is
/// mid-string.
fn write_non_ascii(f: &mut fmt::Formatter<'_>, c: char) -> fmt::Result {
    let pair = format!(" {c}");
    for escaped in pair.escape_debug().skip(1) {
        f.write_char(escaped)?;
    }
    Ok(())
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(x) => write_float(f, *x),
            Value::Decimal(d) => write_decimal(f, d),
            Value::Str(s) => write!(f, "{s}"),
            Value::Bytes(b) => write!(f, "{}", bytes_repr(b)),
            Value::Bool(b) => write!(f, "{b}"),
            Value::None => write!(f, "none"),
            Value::List(_) | Value::Dict(_) => write_container(f, self, &mut |_| None),
            Value::Set(elements) => write_set(f, &elements.borrow()),
            Value::Range(range) => write!(f, "{range}"),
            Value::Object(o) => {
                let data = o.borrow();
                match &data.error {
                    Some(state) => write!(f, "{}", state.message),
                    None => write!(f, "<{}>", data.class_name),
                }
            }
            Value::Function(func) => write!(f, "<function {}>", func.name),
            Value::Class(class) => write!(f, "<class {}>", class.name),
            Value::BoundMethod(m) => {
                write!(f, "<method {}.{}>", receiver_label(&m.receiver), m.method)
            }
            Value::Socket(_) => write!(f, "<socket>"),
            Value::Pup(_) => write!(f, "<pup>"),
            Value::Bowl(_) => write!(f, "<bowl>"),
        }
    }
}

/// A List or Dict being printed, and how far along it is. A Dict is walked from
/// a snapshot of its entries.
enum Open {
    List(Shared<Vec<Value>>, usize),
    Dict(Vec<(Key, Value)>, usize),
}

/// `{1, 2}`, and the empty Set as `set()` because `{}` is an empty Dict. Its
/// elements are key types, so a Set never contains a container.
fn write_set(f: &mut fmt::Formatter<'_>, elements: &KeySet) -> fmt::Result {
    if elements.is_empty() {
        return f.write_str("set()");
    }
    f.write_char('{')?;
    for (at, key) in elements.keys().enumerate() {
        if at > 0 {
            f.write_str(", ")?;
        }
        write!(f, "{key}")?;
    }
    f.write_char('}')
}

/// The text an object's `show` hook gives it inside a container, `None` for a
/// value without one; a hook that fails stops the writing with `fmt::Error`.
type ShowHook<'h> = dyn FnMut(&Value) -> Option<Result<String, fmt::Error>> + 'h;

/// `v` as `bark` prints it, an object through its `show` hook, also inside a
/// List or Dict. A hook that fails, or returns no Str, fails the display.
pub fn display(v: &Value, engine: &mut dyn Engine) -> DogeResult<String> {
    match v {
        Value::Str(s) => return Ok(s.to_string()),
        Value::Object(_) => {
            if let Some(text) = crate::hooks::shown(v, engine) {
                return text;
            }
            return Ok(v.to_string());
        }
        Value::List(_) | Value::Dict(_) => {}
        other => return Ok(other.to_string()),
    }
    let mut failed = None;
    let mut out = String::new();
    let mut hook = |item: &Value| match crate::hooks::shown(item, engine)? {
        Ok(text) => Some(Ok(text)),
        Err(err) => {
            failed = Some(err);
            Some(Err(fmt::Error))
        }
    };
    let written = write_container(&mut out, v, &mut hook);
    match failed {
        Some(err) => Err(err),
        None => written
            .map(|()| out)
            .map_err(|_| DogeError::type_error("doge could not display this value")),
    }
}

/// `v` as the REPL echoes it: as it shows inside a List (a Str quoted), an
/// object through its `show` hook.
pub fn echo(v: &Value, engine: &mut dyn Engine) -> DogeResult<String> {
    match v {
        Value::Object(_) => match crate::hooks::shown(v, engine) {
            Some(text) => text,
            None => Ok(v.repr().to_string()),
        },
        Value::List(_) | Value::Dict(_) => display(v, engine),
        other => Ok(other.repr().to_string()),
    }
}

/// Prints nested Lists and Dicts with a loop over an explicit stack rather than
/// recursion, so any depth prints. A container met again while it is still
/// open contains itself, and prints as `[...]` or `{...}` there.
fn write_container(f: &mut dyn fmt::Write, root: &Value, hook: &mut ShowHook) -> fmt::Result {
    let mut stack: Vec<(Open, *const ())> = Vec::new();
    let mut open: HashSet<*const ()> = HashSet::new();
    write_item(f, root, (&mut stack, &mut open), hook)?;
    while let Some((frame, id)) = stack.last_mut() {
        let next = match frame {
            Open::List(items, at) => {
                let item = items.borrow().get(*at).cloned();
                item.map(|item| (*at, None, item))
            }
            Open::Dict(entries, at) => entries
                .get(*at)
                .map(|(key, value)| (*at, Some(key.clone()), value.clone())),
        };
        match next {
            Some((at, key, item)) => {
                match frame {
                    Open::List(_, at) | Open::Dict(_, at) => *at = at.saturating_add(1),
                }
                if at > 0 {
                    f.write_str(", ")?;
                }
                if let Some(key) = key {
                    write!(f, "{key}")?;
                    f.write_str(": ")?;
                }
                write_item(f, &item, (&mut stack, &mut open), hook)?;
            }
            None => {
                f.write_str(if matches!(frame, Open::List(..)) {
                    "]"
                } else {
                    "}"
                })?;
                open.remove(id);
                stack.pop();
            }
        }
    }
    Ok(())
}

/// Writes one value as it shows inside a container (its [`Repr`], or an
/// object's `show`), or opens a nested List or Dict on the stack.
fn write_item(
    f: &mut dyn fmt::Write,
    v: &Value,
    (stack, open): (&mut Vec<(Open, *const ())>, &mut HashSet<*const ()>),
    hook: &mut ShowHook,
) -> fmt::Result {
    match v {
        Value::List(items) => {
            let id = Rc::as_ptr(items) as *const ();
            if !open.insert(id) {
                return f.write_str("[...]");
            }
            stack.push((Open::List(items.clone(), 0), id));
            f.write_str("[")
        }
        Value::Dict(entries) => {
            let id = Rc::as_ptr(entries) as *const ();
            if !open.insert(id) {
                return f.write_str("{...}");
            }
            let snapshot = entries
                .borrow()
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            stack.push((Open::Dict(snapshot, 0), id));
            f.write_str("{")
        }
        Value::Object(_) => match hook(v) {
            Some(text) => f.write_str(&text?),
            None => write!(f, "{}", v.repr()),
        },
        other => write!(f, "{}", other.repr()),
    }
}

/// Past this many digits an Int in an error message is abbreviated.
const BRIEF_INT_DIGITS: usize = 40;

/// Digits kept at each end of an abbreviated Int.
const BRIEF_INT_EDGE: usize = 10;

/// An Int as an error message shows it: up to 40 digits in full, a longer one
/// as its first and last ten digits and its digit count,
/// `1000000000…0000000000 (401 digits)`.
pub(crate) fn brief_int(n: &Int) -> String {
    if n.small().is_some() {
        return n.to_string();
    }
    let digits = n.abs().to_string();
    if digits.len() <= BRIEF_INT_DIGITS {
        return n.to_string();
    }
    let sign = if n.is_negative() { "-" } else { "" };
    let edge = |skipped: usize| -> String {
        digits
            .bytes()
            .skip(skipped)
            .take(BRIEF_INT_EDGE)
            .map(char::from)
            .collect()
    };
    format!(
        "{sign}{}…{} ({} digits)",
        edge(0),
        edge(digits.len().saturating_sub(BRIEF_INT_EDGE)),
        digits.len()
    )
}

/// Text as a message quotes it: the Str literal that reads back as it, every
/// hidden character escaped.
pub(crate) struct Quoted<'a>(pub(crate) &'a str);

impl fmt::Display for Quoted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_str_repr(f, self.0)
    }
}

/// A value as an error message shows it: [`brief_int`] for an Int, otherwise
/// as `bark` prints it.
pub(crate) fn brief(v: &Value) -> String {
    match v {
        Value::Int(n) => brief_int(n),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_int_in_a_message_is_abbreviated() {
        use num_bigint::BigInt;
        let ten_to = |exp: u32| -> Int { Int::from(BigInt::from(10).pow(exp)) };
        assert_eq!(
            brief_int(&ten_to(400)),
            "1000000000…0000000000 (401 digits)"
        );
        assert_eq!(
            brief_int(&Int::from(-(BigInt::from(10).pow(400) + BigInt::from(7)))),
            "-1000000000…0000000007 (401 digits)"
        );
        let forty = BigInt::from(10).pow(40) - 1;
        assert_eq!(brief_int(&Int::from(&forty)), forty.to_string());
        assert_eq!(brief_int(&Int::from(-forty.clone())), format!("-{forty}"));
        assert_eq!(brief_int(&ten_to(40)), "1000000000…0000000000 (41 digits)");
        assert_eq!(brief(&Value::int(ten_to(400))), brief_int(&ten_to(400)));
        assert_eq!(brief(&Value::Float(2.5)), "2.5");
        assert_eq!(Value::int(ten_to(400)).to_string(), ten_to(400).to_string());
    }

    #[test]
    fn scalars_format_python_style() {
        assert_eq!(Value::int(7).to_string(), "7");
        assert_eq!(Value::Float(2.5).to_string(), "2.5");
        assert_eq!(Value::Float(3.0).to_string(), "3.0");
        assert_eq!(Value::str("kabosu").to_string(), "kabosu");
        assert_eq!(Value::Bool(true).to_string(), "true");
        assert_eq!(Value::None.to_string(), "none");
    }

    fn shown(x: f64) -> String {
        Value::Float(x).to_string()
    }

    #[test]
    fn floats_switch_to_scientific_outside_exponents_minus_4_to_15() {
        assert_eq!(shown(1e15), "1000000000000000.0");
        assert_eq!(shown(9_999_999_999_999_998.0), "9999999999999998.0");
        assert_eq!(shown(1e16), "1e16");
        assert_eq!(shown(-1e16), "-1e16");
        assert_eq!(shown(123_456_789_012_345.67), "123456789012345.67");
        assert_eq!(shown(0.0001), "0.0001");
        assert_eq!(shown(0.000_099_999_999_999_999_99), "9.999999999999999e-5");
        assert_eq!(shown(0.00001), "1e-5");
        assert_eq!(shown(1e300), "1e300");
        assert_eq!(shown(1.000_000_000_000_000_6e-10), "1.0000000000000006e-10");
        assert_eq!(shown(2f64.powi(60)), "1.152921504606847e18");
        assert_eq!(shown(-2.5e-7), "-2.5e-7");
        assert_eq!(shown(0.1 + 0.2), "0.30000000000000004");
    }

    #[test]
    fn float_extremes_and_zeros_print_in_full() {
        assert_eq!(shown(f64::MAX), "1.7976931348623157e308");
        assert_eq!(shown(f64::MIN_POSITIVE), "2.2250738585072014e-308");
        assert_eq!(shown(f64::from_bits(1)), "5e-324");
        assert_eq!(shown(0.0), "0.0");
        assert_eq!(shown(-0.0), "-0.0");
        assert_eq!(shown(f64::INFINITY), "inf");
        assert_eq!(shown(f64::NEG_INFINITY), "-inf");
        assert_eq!(shown(f64::NAN), "NaN");
    }

    /// The literal grammar: digits, an optional fraction, an optional exponent
    /// with an optional `-`, after an optional leading `-`.
    fn reads_as_a_literal(text: &str) -> bool {
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        let unsigned = text.strip_prefix('-').unwrap_or(text);
        let (mantissa, exponent) = match unsigned.split_once('e') {
            Some((m, e)) => (m, Some(e.strip_prefix('-').unwrap_or(e))),
            None => (unsigned, None),
        };
        let mantissa_ok = match mantissa.split_once('.') {
            Some((whole, fraction)) => digits(whole) && digits(fraction),
            None => digits(mantissa),
        };
        mantissa_ok && exponent.is_none_or(digits)
    }

    #[test]
    fn every_finite_float_prints_as_a_literal_that_reads_back_exactly() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut bits = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let edges = [0.0, -0.0, 1.0, 0.1, 1e-4, 1e16, f64::MAX, f64::MIN_POSITIVE];
        let random = (0..200_000).map(|_| f64::from_bits(bits()));
        for x in edges.into_iter().chain(random).filter(|x| x.is_finite()) {
            let text = shown(x);
            assert!(reads_as_a_literal(&text), "{text} is not literal syntax");
            let back: f64 = text.parse().unwrap();
            assert_eq!(back.to_bits(), x.to_bits(), "{text} reads back as {back:e}");
            let scientific = text.contains('e');
            let plain_range = (1e-4..1e16).contains(&x.abs()) || x == 0.0;
            assert_eq!(scientific, !plain_range, "{text}");
            assert!(scientific || text.contains('.'), "{text} lost its point");
        }
    }

    #[test]
    fn decimals_print_at_their_own_scale() {
        use std::str::FromStr;
        let d = Value::decimal(bigdecimal::BigDecimal::from_str("0.10").unwrap());
        assert_eq!(d.to_string(), "0.10");
        assert_eq!(Value::list(vec![d]).to_string(), "[0.10]");
    }

    #[test]
    fn decimals_print_plain_and_switch_to_doge_scientific_far_out() {
        let shown = |text: &str| Value::decimal(text.parse().unwrap()).to_string();
        let cases = [
            ("0.00", "0.00"),
            ("-0.0", "0.0"),
            ("0e3", "0"),
            ("0.0000000", "0e-7"),
            ("12.345", "12.345"),
            ("-1.50", "-1.50"),
            ("0.000001", "0.000001"),
            ("0.0000001", "1e-7"),
            ("-1.50e-7", "-1.50e-7"),
            ("1.5e3", "1500"),
            ("123e5", "12300000"),
            ("1e15", "1000000000000000"),
            ("1e16", "1e16"),
            ("1e30", "1e30"),
            ("1.5e30", "1.5e30"),
            ("12e20", "1.2e21"),
            ("-1e30", "-1e30"),
            ("100000000000000000000", "100000000000000000000"),
        ];
        for (text, want) in cases {
            assert_eq!(shown(text), want, "dec(\"{text}\")");
            let back: bigdecimal::BigDecimal = want.parse().unwrap();
            assert_eq!(
                back,
                text.parse::<bigdecimal::BigDecimal>().unwrap(),
                "{want} reads back"
            );
        }
    }

    #[test]
    fn strings_are_bare_at_top_level_but_quoted_when_nested() {
        assert_eq!(Value::str("wow").to_string(), "wow");
        let list = Value::list(vec![Value::str("a"), Value::int(1)]);
        assert_eq!(list.to_string(), "[\"a\", 1]");
    }

    #[test]
    fn a_str_repr_reads_back_as_the_same_literal() {
        let repr = |s: &str| Value::str(s).repr().to_string();
        assert_eq!(repr("wow"), "\"wow\"");
        assert_eq!(repr("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(repr("{x} }"), "\"\\{x} }\"");
        assert_eq!(repr("\n\t\r\0"), "\"\\n\\t\\r\\0\"");
        assert_eq!(repr("\u{1b}[0m\u{7f}"), "\"\\x1b[0m\\x7f\"");
        assert_eq!(repr("héllo 🐶"), "\"héllo 🐶\"");
        assert_eq!(repr("e\u{301}"), "\"e\u{301}\"");
        assert_eq!(
            repr("a\u{200b}b\u{85}\u{2028}"),
            "\"a\\u{200b}b\\u{85}\\u{2028}\""
        );
        assert_eq!(Value::int(7).repr().to_string(), "7");
        assert_eq!(Value::None.repr().to_string(), "none");
    }

    #[test]
    fn strings_inside_containers_are_escaped() {
        let list = Value::list(vec![Value::str("a\"b"), Value::str("line\n")]);
        assert_eq!(list.to_string(), "[\"a\\\"b\", \"line\\n\"]");
        let mut map = crate::ordered_map::OrderedMap::new();
        map.insert("k\"ey".to_string(), Value::str("{v}"));
        assert_eq!(Value::dict(map).to_string(), "{\"k\\\"ey\": \"\\{v}\"}");
    }

    #[test]
    fn dict_formats_with_quoted_keys_in_insertion_order() {
        let mut map = crate::ordered_map::OrderedMap::new();
        map.insert("name".to_string(), Value::str("kabosu"));
        map.insert("age".to_string(), Value::int(7));
        assert_eq!(
            Value::dict(map).to_string(),
            "{\"name\": \"kabosu\", \"age\": 7}"
        );
    }

    #[test]
    fn a_container_that_contains_itself_prints_a_marker_there() {
        let xs = crate::value::self_containing_list();
        assert_eq!(xs.to_string(), "[1, [...]]");
        assert_eq!(
            Value::list(vec![xs.clone(), xs]).to_string(),
            "[[1, [...]], [1, [...]]]"
        );
        let d = Value::dict(crate::ordered_map::OrderedMap::new());
        if let Value::Dict(entries) = &d {
            entries.borrow_mut().insert("me", d.clone());
            entries
                .borrow_mut()
                .insert("list", Value::list(vec![d.clone()]));
        }
        assert_eq!(d.to_string(), "{\"me\": {...}, \"list\": [{...}]}");
        assert_eq!(format!("{d:?}"), "Dict({\"me\": {...}, \"list\": [{...}]})");
    }

    #[test]
    fn a_very_deep_structure_prints_without_recursing() {
        let mut deep = Value::list(Vec::new());
        for _ in 0..200_000 {
            deep = Value::list(vec![deep]);
        }
        let text = deep.to_string();
        assert_eq!(text.len(), 2 * 200_001);
        assert!(text.starts_with("[[[") && text.ends_with("]]]"));
    }

    #[test]
    fn object_prints_its_class_in_angle_brackets() {
        assert_eq!(Value::object(0, "Shibe").to_string(), "<Shibe>");
    }

    #[test]
    fn function_prints_its_name_in_angle_brackets() {
        assert_eq!(
            Value::function(0, "greet", vec![]).to_string(),
            "<function greet>"
        );
    }

    #[test]
    fn bound_method_prints_its_receiver_and_name() {
        let obj = Value::object(0, "Shibe");
        assert_eq!(
            Value::bound_method(obj, "speak").to_string(),
            "<method Shibe.speak>"
        );
        let list = Value::list(vec![]);
        assert_eq!(
            Value::bound_method(list, "append").to_string(),
            "<method List.append>"
        );
    }

    #[test]
    fn bytes_print_in_b_quote_form_with_hex_escapes() {
        assert_eq!(Value::bytes("hi").to_string(), "b\"hi\"");
        assert_eq!(
            Value::bytes([0x00, 0xff, b'"', b'\\']).to_string(),
            "b\"\\x00\\xff\\\"\\\\\""
        );
        assert_eq!(
            Value::list(vec![Value::bytes("hi")]).to_string(),
            "[b\"hi\"]"
        );
    }

    #[test]
    fn an_error_prints_its_message_and_shows_its_class_in_a_collection() {
        let err = crate::error_object::error_value(
            &crate::error::DogeError::type_error("much wrong"),
            &[("s.doge", &[] as &[&str])][..],
        );
        assert_eq!(err.to_string(), "much wrong");
        assert_eq!(
            Value::list(vec![err]).to_string(),
            "[<TypeError: much wrong>]"
        );
    }
}
