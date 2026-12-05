//! Format specs in interpolation holes (`"{price:,.2f}"`, docs/SYNTAX.md). The
//! compiler checks a spec's shape; whether it suits the value is decided here.

use crate::error::{DogeError, DogeResult};
use crate::functions::Engine;
use crate::ops::check_decimal_digits;
use crate::value::Value;

/// A hole's format spec, each part in the spec's own spelling as the compiler
/// read it: `fill` any character, `align` one of `<>^`, `sign` one of `-+ `,
/// `grouping` `,` or `_`, `kind` one of `f e % x X o b`.
#[derive(Debug, Clone, Copy)]
pub struct FormatSpec {
    pub fill: Option<char>,
    pub align: Option<char>,
    pub sign: Option<char>,
    pub zero: bool,
    pub width: Option<u16>,
    pub grouping: Option<char>,
    pub precision: Option<u16>,
    pub kind: Option<char>,
}

/// Grouping puts a separator every this many digits, and every
/// [`BASED_GROUP`] digits in hex, octal, or binary.
const DECIMAL_GROUP: usize = 3;
const BASED_GROUP: usize = 4;

/// A number written out: its sign, the digits before any point (the ones
/// grouping and zero padding touch), and what follows them.
struct NumberText {
    negative: bool,
    digits: String,
    rest: String,
}

/// `value` as `spec` says, as a Str. A spec part the value cannot take (a type
/// letter for another type, a sign on a Str) is a catchable `TypeError`.
pub fn format_value(value: &Value, spec: &FormatSpec, engine: &mut dyn Engine) -> DogeResult {
    let is_number = matches!(value, Value::Int(_) | Value::Float(_) | Value::Decimal(_));
    let number = match spec.kind {
        None if !is_number => {
            refuse_number_parts(value, spec)?;
            let text = crate::display::display(value, engine)?;
            return Ok(Value::str(pad(text, spec, '<')));
        }
        None => plain(value),
        Some(letter @ ('x' | 'X' | 'o' | 'b')) => based(value, letter)?,
        Some(letter) => decimal(value, letter, spec.precision)?,
    };
    let group = spec.grouping.map(|sep| {
        let size = match spec.kind {
            Some('x' | 'X' | 'o' | 'b') => BASED_GROUP,
            _ => DECIMAL_GROUP,
        };
        (sep, size)
    });
    let sign = match (number.negative, spec.sign) {
        (true, _) => "-",
        (false, Some('+')) => "+",
        (false, Some(' ')) => " ",
        (false, _) => "",
    };
    let mut digits = number.digits;
    let finite = !matches!(value, Value::Float(x) if !x.is_finite());
    if let (true, true, None, Some(width)) = (finite, spec.zero, spec.align, spec.width) {
        let taken = sign.len().saturating_add(number.rest.chars().count());
        digits = zero_extend(&digits, usize::from(width).saturating_sub(taken), group);
    }
    if let Some((sep, size)) = group {
        digits = grouped(&digits, sep, size);
    }
    Ok(Value::str(pad(
        format!("{sign}{digits}{}", number.rest),
        spec,
        '>',
    )))
}

/// A number in its display form, split for grouping and zero padding.
fn plain(value: &Value) -> NumberText {
    let shown = value.to_string();
    let (negative, body) = match shown.strip_prefix('-') {
        Some(body) => (true, body),
        None => (false, shown.as_str()),
    };
    let split = body
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(body.len());
    let (digits, rest) = body.split_at_checked(split).unwrap_or((body, ""));
    NumberText {
        negative,
        digits: digits.to_string(),
        rest: rest.to_string(),
    }
}

/// `x`, `X`, `o`, `b`: an Int in base 16, 16, 8, or 2, with a `-` but no prefix.
fn based(value: &Value, letter: char) -> DogeResult<NumberText> {
    let (radix, base) = match letter {
        'x' => (16, "hex"),
        'X' => (16, "upper-case hex"),
        'o' => (8, "octal"),
        _ => (2, "binary"),
    };
    let Value::Int(n) = value else {
        return Err(DogeError::type_error(format!(
            "{letter} formats an Int in {base}, got {}",
            value.describe()
        ))
        .with_hint(format!(
            "convert it to an Int first, like {{int(x):{letter}}}"
        )));
    };
    let digits = n.abs().to_bigint().to_str_radix(radix);
    Ok(NumberText {
        negative: n.is_negative(),
        digits: if letter == 'X' {
            digits.to_uppercase()
        } else {
            digits
        },
        rest: String::new(),
    })
}

/// `f`, `e`, `%`: a number in fixed point, scientific notation, or as a
/// percentage, rounded half away from zero on its exact decimal digits (a
/// Float's are the shortest that read back as it, the ones `bark` shows).
fn decimal(value: &Value, letter: char, precision: Option<u16>) -> DogeResult<NumberText> {
    let percent = if letter == '%' { "%" } else { "" };
    let mut digits = match value {
        Value::Float(f) if !f.is_finite() => {
            return Ok(NumberText {
                negative: f.is_sign_negative() && !f.is_nan(),
                digits: String::new(),
                rest: format!("{}{percent}", f.abs()),
            });
        }
        Value::Int(_) | Value::Float(_) | Value::Decimal(_) => Digits::of(value),
        other => {
            return Err(DogeError::type_error(format!(
                "{letter} formats a number, got {}",
                other.describe()
            ))
            .with_hint(format!(
                "convert it to a number first, like {{float(x):{letter}}}"
            )));
        }
    };
    if letter == 'e' {
        return Ok(digits.scientific(precision, matches!(value, Value::Int(_))));
    }
    if letter == '%' {
        digits.shift(2);
    }
    let fraction = match precision {
        Some(places) => {
            digits.round_at(i64::from(places).saturating_neg());
            usize::from(places)
        }
        None => {
            let natural = usize::try_from(digits.exp.saturating_neg()).unwrap_or(0);
            let keeps_point = letter == 'f' && matches!(value, Value::Float(_));
            natural.max(usize::from(keeps_point))
        }
    };
    let (whole, fraction) = digits.positional(fraction)?;
    let point = if fraction.is_empty() { "" } else { "." };
    Ok(NumberText {
        negative: digits.negative,
        digits: whole,
        rest: format!("{point}{fraction}{percent}"),
    })
}

/// A finite number as `digits × 10^exp`: decimal digits with no leading zero
/// (`"0"` for zero) and a power of ten.
struct Digits {
    negative: bool,
    digits: Vec<u8>,
    exp: i64,
}

impl Digits {
    fn of(value: &Value) -> Digits {
        let (negative, text, exp) = match value {
            Value::Float(f) => {
                let shortest = format!("{:e}", f.abs());
                let (mantissa, exp) = shortest.split_once('e').unwrap_or((&shortest, "0"));
                let exp: i64 = exp.parse().unwrap_or(0);
                let fraction = mantissa.split_once('.').map_or(0, |(_, frac)| frac.len());
                (
                    f.is_sign_negative(),
                    mantissa.replace('.', ""),
                    exp.saturating_sub(i64::try_from(fraction).unwrap_or(0)),
                )
            }
            Value::Decimal(d) => {
                let (unscaled, scale) = d.as_bigint_and_exponent();
                (
                    unscaled.sign() == num_bigint::Sign::Minus,
                    unscaled.magnitude().to_string(),
                    scale.saturating_neg(),
                )
            }
            Value::Int(n) => (n.is_negative(), n.abs().to_string(), 0),
            _ => (false, "0".to_string(), 0),
        };
        let mut digits = Digits {
            negative,
            digits: text.into_bytes(),
            exp: 0,
        };
        digits.shift(exp);
        digits
    }

    /// Multiply by `10^by`. A zero keeps no positive exponent, which would only
    /// write zeros before the point (`000%`).
    fn shift(&mut self, by: i64) {
        self.exp = self.exp.saturating_add(by);
        if self.digits.iter().all(|digit| *digit == b'0') {
            self.exp = self.exp.min(0);
        }
    }

    fn len(&self) -> i64 {
        i64::try_from(self.digits.len()).unwrap_or(i64::MAX)
    }

    /// Round half away from zero to a multiple of `10^at`.
    fn round_at(&mut self, at: i64) {
        if self.exp >= at {
            return;
        }
        let dropped = at.saturating_sub(self.exp);
        let len = self.len();
        if dropped > len {
            self.digits = vec![b'0'];
            self.exp = at;
            return;
        }
        let keep = usize::try_from(len.saturating_sub(dropped)).unwrap_or(0);
        let up = self.digits.get(keep).is_some_and(|digit| *digit >= b'5');
        self.digits.truncate(keep);
        if up {
            increment(&mut self.digits);
        } else if self.digits.is_empty() {
            self.digits.push(b'0');
        }
        self.exp = at;
    }

    /// The digits before and after the point, with exactly `fraction` after
    /// it; the number already has no more than that many.
    fn positional(&self, fraction: usize) -> DogeResult<(String, String)> {
        let point = self.len().saturating_add(self.exp);
        check_decimal_digits(
            u128::try_from(point.max(1))
                .unwrap_or(u128::MAX)
                .saturating_add(fraction as u128),
            "this formatted number",
            "format it with the e type instead, like {x:.2e}",
        )?;
        let text = String::from_utf8_lossy(&self.digits);
        let count = |n: i64| usize::try_from(n).unwrap_or(0);
        if self.exp >= 0 {
            let zeros = "0".repeat(count(self.exp));
            return Ok((format!("{text}{zeros}"), "0".repeat(fraction)));
        }
        let (whole, after) = if point > 0 {
            let (whole, after) = text.split_at_checked(count(point)).unwrap_or((&text, ""));
            (whole.to_string(), after.to_string())
        } else {
            let leading = "0".repeat(count(point.saturating_neg()));
            ("0".to_string(), format!("{leading}{text}"))
        };
        let trailing = "0".repeat(fraction.saturating_sub(after.len()));
        Ok((whole, format!("{after}{trailing}")))
    }

    /// `d.ddd` and an exponent: `precision` digits after the point, or every
    /// digit the number has, less its trailing zeros when `trim` (an Int's).
    fn scientific(mut self, precision: Option<u16>, trim: bool) -> NumberText {
        match precision {
            Some(places) => {
                let at = self
                    .exp
                    .saturating_add(self.len())
                    .saturating_sub(i64::from(places))
                    .saturating_sub(1);
                self.round_at(at);
                if self.digits.len() > usize::from(places).saturating_add(1) {
                    self.digits.pop();
                    self.exp = self.exp.saturating_add(1);
                }
            }
            None => {
                while trim && self.digits.len() > 1 && self.digits.last() == Some(&b'0') {
                    self.digits.pop();
                    self.exp = self.exp.saturating_add(1);
                }
            }
        }
        let places = precision.map_or(self.digits.len().saturating_sub(1), usize::from);
        let exponent = self.exp.saturating_add(self.len()).saturating_sub(1);
        let text = String::from_utf8_lossy(&self.digits);
        let (first, after) = text.split_at_checked(1).unwrap_or(("0", ""));
        let trailing = "0".repeat(places.saturating_sub(after.len()));
        let point = if places == 0 { "" } else { "." };
        NumberText {
            negative: self.negative,
            digits: first.to_string(),
            rest: format!("{point}{after}{trailing}e{exponent}"),
        }
    }
}

/// Add one to a run of decimal digits, growing it on a carry out of the top.
fn increment(digits: &mut Vec<u8>) {
    for digit in digits.iter_mut().rev() {
        if *digit == b'9' {
            *digit = b'0';
        } else {
            *digit = digit.saturating_add(1);
            return;
        }
    }
    digits.insert(0, b'1');
}

/// Zeros before `digits` until, grouped as `group` says, they fill `room`
/// characters. A separator never leads, so a group may grow a digit past it.
fn zero_extend(digits: &str, room: usize, group: Option<(char, usize)>) -> String {
    let shown = |count: usize| match group {
        Some((_, size)) => {
            count.saturating_add(count.saturating_sub(1).checked_div(size).unwrap_or(0))
        }
        None => count,
    };
    let mut count = digits.len();
    while shown(count) < room {
        count = count.saturating_add(1);
    }
    format!("{}{digits}", "0".repeat(count.saturating_sub(digits.len())))
}

/// `sep` between every `size` digits, counted from the right.
fn grouped(digits: &str, sep: char, size: usize) -> String {
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && digits.len().saturating_sub(at).checked_rem(size) == Some(0) {
            out.push(sep);
        }
        out.push(digit);
    }
    out
}

/// `text` widened to the spec's width with its fill, placed by its align or
/// `default_align`. The `0` flag with an align fills with zeros.
fn pad(text: String, spec: &FormatSpec, default_align: char) -> String {
    let width = spec.width.map_or(0, usize::from);
    let missing = width.saturating_sub(text.chars().count());
    if missing == 0 {
        return text;
    }
    let fill = spec.fill.unwrap_or(if spec.zero && spec.align.is_some() {
        '0'
    } else {
        ' '
    });
    let before = match spec.align.unwrap_or(default_align) {
        '<' => 0,
        '^' => missing / 2,
        _ => missing,
    };
    let mut out = String::new();
    out.extend(std::iter::repeat_n(fill, before));
    out.push_str(&text);
    out.extend(std::iter::repeat_n(fill, missing.saturating_sub(before)));
    out
}

/// A sign, the `0` flag, or grouping on a value that is not a number.
fn refuse_number_parts(value: &Value, spec: &FormatSpec) -> DogeResult<()> {
    let got = value.describe();
    let problem = if let Some(sign) = spec.sign {
        Some((
            format!("a {sign:?} sign in a format spec needs a number, got {got}"),
            format!("drop the {sign:?} from the spec, or format a number"),
        ))
    } else if spec.zero {
        Some((
            format!("the 0 flag pads a number with zeros, got {got}"),
            "pad with a fill instead, like {s:0>5}".to_string(),
        ))
    } else {
        spec.grouping.map(|sep| {
            (
                format!("{sep} groups a number's digits, got {got}"),
                format!("drop the {sep} from the spec, or format a number"),
            )
        })
    };
    match problem {
        Some((message, hint)) => Err(DogeError::type_error(message).with_hint(hint)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Int;

    fn spec(text: &str) -> FormatSpec {
        let mut spec = FormatSpec {
            fill: None,
            align: None,
            sign: None,
            zero: false,
            width: None,
            grouping: None,
            precision: None,
            kind: None,
        };
        let chars: Vec<char> = text.chars().collect();
        let mut at = 0;
        if chars.len() > 1 && "<>^".contains(chars[1]) {
            spec.fill = Some(chars[0]);
            at = 1;
        }
        while at < chars.len() {
            let c = chars[at];
            match c {
                '<' | '>' | '^' => spec.align = Some(c),
                '+' | '-' | ' ' => spec.sign = Some(c),
                '0' if spec.width.is_none() && !spec.zero => spec.zero = true,
                ',' | '_' => spec.grouping = Some(c),
                '.' => {
                    let end = chars[at + 1..]
                        .iter()
                        .position(|c| !c.is_ascii_digit())
                        .map_or(chars.len(), |len| at + 1 + len);
                    let digits: String = chars[at + 1..end].iter().collect();
                    spec.precision = digits.parse().ok();
                    at = end;
                    continue;
                }
                '0'..='9' => {
                    let width =
                        spec.width.unwrap_or(0) * 10 + c.to_digit(10).map_or(0, |d| d as u16);
                    spec.width = Some(width);
                }
                _ => spec.kind = Some(c),
            }
            at += 1;
        }
        spec
    }

    fn shown(value: Value, text: &str) -> String {
        match format_value(&value, &spec(text), &mut crate::functions::NoProgram) {
            Ok(Value::Str(s)) => s.to_string(),
            Ok(other) => panic!("a formatted value is a Str, got {other}"),
            Err(err) => format!("error: {}", err.message),
        }
    }

    fn float(f: f64) -> Value {
        Value::Float(f)
    }

    fn int(n: i64) -> Value {
        Value::Int(Int::from(n))
    }

    fn dec(text: &str) -> Value {
        Value::decimal(text.parse().expect("a Decimal literal"))
    }

    #[test]
    fn fixed_rounds_half_away_from_zero_on_the_shown_digits() {
        assert_eq!(shown(float(1234.5), ".2f"), "1234.50");
        assert_eq!(shown(float(1234.5), ",.2f"), "1,234.50");
        assert_eq!(shown(float(2.675), ".2f"), "2.68");
        assert_eq!(shown(float(-2.675), ".2f"), "-2.68");
        assert_eq!(shown(float(0.5), ".0f"), "1");
        assert_eq!(shown(float(9.995), ".2f"), "10.00");
        assert_eq!(shown(float(-0.001), ".2f"), "-0.00");
        assert_eq!(shown(int(3), ".2f"), "3.00");
        assert_eq!(shown(dec("2.675"), ".2f"), "2.68");
        assert_eq!(shown(float(0.0001234), ".3f"), "0.000");
        assert_eq!(shown(float(3.0), "f"), "3.0");
        assert_eq!(shown(float(1e20), "f"), "100000000000000000000.0");
        assert_eq!(shown(dec("1.50"), "f"), "1.50");
    }

    #[test]
    fn scientific_and_percent() {
        assert_eq!(shown(float(1500000.0), ".2e"), "1.50e6");
        assert_eq!(shown(float(1500000.0), "e"), "1.5e6");
        assert_eq!(shown(int(1500000), "e"), "1.5e6");
        assert_eq!(shown(float(0.00012), ".1e"), "1.2e-4");
        assert_eq!(shown(float(9.99), ".1e"), "1.0e1");
        assert_eq!(shown(float(0.0), ".2e"), "0.00e0");
        assert_eq!(shown(float(0.257), ".1%"), "25.7%");
        assert_eq!(shown(float(0.25), "%"), "25%");
        assert_eq!(shown(float(f64::INFINITY), ".2f"), "inf");
        assert_eq!(shown(float(f64::NEG_INFINITY), "%"), "-inf%");
    }

    #[test]
    fn zero_never_grows_zeros_before_the_point() {
        assert_eq!(shown(float(0.0), "%"), "0%");
        assert_eq!(shown(int(0), "%"), "0%");
        assert_eq!(shown(float(0.0), ".1%"), "0.0%");
        assert_eq!(shown(float(-0.0), "%"), "-0%");
        assert_eq!(shown(dec("-0.0"), "%"), "0%");
        assert_eq!(shown(dec("0.000"), "%"), "0.0%");
        assert_eq!(shown(dec("0e3"), "f"), "0");
        assert_eq!(shown(dec("0e3"), ".1f"), "0.0");
        assert_eq!(shown(dec("0e3"), "e"), "0e0");
    }

    #[test]
    fn width_fill_align_and_sign() {
        assert_eq!(shown(int(42), ">6"), "    42");
        assert_eq!(shown(int(42), "6"), "    42");
        assert_eq!(shown(Value::str("doge"), "*^10"), "***doge***");
        assert_eq!(shown(Value::str("doge"), "*^7"), "*doge**");
        assert_eq!(shown(Value::str("ab"), "4"), "ab  ");
        assert_eq!(shown(int(3), "+"), "+3");
        assert_eq!(shown(int(3), " "), " 3");
        assert_eq!(shown(int(7), "03"), "007");
        assert_eq!(shown(int(-7), "04"), "-007");
        assert_eq!(shown(int(7), "<03"), "700");
        assert_eq!(shown(int(1234), "08,"), "0,001,234");
        assert_eq!(shown(Value::Bool(true), ">6"), "  true");
    }

    #[test]
    fn bases_and_grouping() {
        assert_eq!(shown(int(255), "x"), "ff");
        assert_eq!(shown(int(255), "X"), "FF");
        assert_eq!(shown(int(5), "b"), "101");
        assert_eq!(shown(int(8), "o"), "10");
        assert_eq!(shown(int(-255), "x"), "-ff");
        assert_eq!(shown(int(0xdead_beef), "_x"), "dead_beef");
        assert_eq!(shown(int(1234567), "_"), "1_234_567");
        assert_eq!(shown(float(-1234567.5), ","), "-1,234,567.5");
    }

    #[test]
    fn a_spec_the_value_cannot_take_is_a_type_error() {
        assert_eq!(
            shown(float(2.5), "x"),
            "error: x formats an Int in hex, got a Float"
        );
        assert_eq!(
            shown(Value::str("a"), ".2f"),
            "error: f formats a number, got a Str"
        );
        assert_eq!(
            shown(Value::str("a"), ","),
            "error: , groups a number's digits, got a Str"
        );
        assert_eq!(
            shown(Value::str("a"), "+"),
            "error: a '+' sign in a format spec needs a number, got a Str"
        );
        assert_eq!(
            shown(Value::str("a"), "05"),
            "error: the 0 flag pads a number with zeros, got a Str"
        );
    }
}
