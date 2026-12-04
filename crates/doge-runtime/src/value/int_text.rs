//! Reading an Int from digit text in sub-quadratic time. `num-bigint` parses one
//! machine word of digits at a time, multiplying the whole value so far for each,
//! which is quadratic; a long run splits in halves on powers of the radix
//! instead, so parsing rides `num-bigint`'s sub-quadratic multiplication. (Its
//! printing already divides and conquers with a sub-quadratic division.)

use num_bigint::{BigInt, Sign};

/// Digit runs up to this length parse through `num-bigint` directly.
const LEAF_PARSE_DIGITS: usize = 4096;

/// The value of `digits` (most significant first), or `None` when one is not
/// below `radix`.
fn from_digit_values(digits: &[u8], radix: u32) -> Option<BigInt> {
    if digits.len() <= LEAF_PARSE_DIGITS || radix.is_power_of_two() {
        return BigInt::from_radix_be(Sign::Plus, digits, radix);
    }
    let mut powers = vec![(
        BigInt::from(radix).pow(LEAF_PARSE_DIGITS as u32),
        LEAF_PARSE_DIGITS,
    )];
    while let Some((value, len)) = powers
        .last()
        .filter(|(_, len)| len.saturating_mul(2) < digits.len())
    {
        let next = (value * value, len.saturating_mul(2));
        powers.push(next);
    }
    Some(parse_halves(digits, radix, &powers))
}

fn parse_halves(digits: &[u8], radix: u32, powers: &[(BigInt, usize)]) -> BigInt {
    let Some(((power, low_len), lower)) = powers.split_last() else {
        return BigInt::from_radix_be(Sign::Plus, digits, radix).unwrap_or_default();
    };
    if digits.len() <= *low_len {
        return parse_halves(digits, radix, lower);
    }
    let (high, low) = digits.split_at(digits.len().saturating_sub(*low_len));
    parse_halves(high, radix, lower) * power + parse_halves(low, radix, lower)
}

/// A digit run with an optional sign and `_` separators, each between two
/// digits, in `radix`; `None` when the text is not exactly that. A `0x`, `0o`, or
/// `0b` prefix is accepted when `prefixed` and it names `radix`.
pub(crate) fn parse_int_text(text: &str, radix: u32, prefixed: bool) -> Option<BigInt> {
    let (sign, unsigned) = split_sign(text);
    let body = if prefixed {
        strip_radix_prefix(unsigned, radix)
    } else {
        unsigned
    };
    let digits = digit_values(body, radix)?;
    let magnitude = from_digit_values(&digits, radix)?;
    Some(if sign == Sign::Minus {
        -magnitude
    } else {
        magnitude
    })
}

fn split_sign(text: &str) -> (Sign, &str) {
    if let Some(rest) = text.strip_prefix('-') {
        (Sign::Minus, rest)
    } else {
        (Sign::Plus, text.strip_prefix('+').unwrap_or(text))
    }
}

fn strip_radix_prefix(text: &str, radix: u32) -> &str {
    let marker = match radix {
        2 => 'b',
        8 => 'o',
        16 => 'x',
        _ => return text,
    };
    text.strip_prefix('0')
        .and_then(|rest| rest.strip_prefix([marker, marker.to_ascii_uppercase()]))
        .unwrap_or(text)
}

/// Each digit's value, or `None` for an empty run, a character that is not a
/// digit of `radix`, or a `_` that is not between two digits.
fn digit_values(text: &str, radix: u32) -> Option<Vec<u8>> {
    if !underscores_between_digits(text, |b| b.is_ascii_alphanumeric()) {
        return None;
    }
    text.chars()
        .filter(|&c| c != '_')
        .map(|c| c.to_digit(radix).and_then(|d| u8::try_from(d).ok()))
        .collect::<Option<Vec<u8>>>()
        .filter(|digits| !digits.is_empty())
}

/// Every `_` sits between two bytes `digit` accepts.
pub(crate) fn underscores_between_digits(text: &str, digit: fn(u8) -> bool) -> bool {
    let bytes = text.as_bytes().iter().copied();
    let before = std::iter::once(None).chain(bytes.clone().map(Some));
    let after = bytes.clone().map(Some).skip(1).chain(std::iter::once(None));
    bytes
        .zip(before)
        .zip(after)
        .all(|((b, prev), next)| b != b'_' || (prev.is_some_and(digit) && next.is_some_and(digit)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Int;

    #[test]
    fn parsing_matches_num_bigint_on_every_size() {
        for len in [1usize, 19, 4096, 4097, 20_000, 70_001] {
            let text: String = (0..len)
                .map(|i| char::from(b'1' + (i * 7 % 9) as u8))
                .collect();
            let expected: BigInt = text.parse().unwrap();
            assert_eq!(parse_int_text(&text, 10, false), Some(expected), "{len}");
        }
        let hex = "f".repeat(9000);
        assert_eq!(
            parse_int_text(&hex, 16, false),
            BigInt::parse_bytes(hex.as_bytes(), 16)
        );
        let base7 = "6".repeat(9000);
        assert_eq!(
            parse_int_text(&base7, 7, false),
            BigInt::parse_bytes(base7.as_bytes(), 7)
        );
    }

    #[test]
    fn a_huge_int_reads_back_from_its_printed_digits() {
        let n = BigInt::from(7u8).pow(200_000);
        let text = Int::from(n.clone()).to_string();
        assert_eq!(text.len(), 169_020);
        assert_eq!(parse_int_text(&text, 10, false), Some(n.clone()));
        assert_eq!(parse_int_text(&format!("-{text}"), 10, false), Some(-n));
    }

    #[test]
    fn separators_and_prefixes() {
        let parse = |text: &str, radix: u32, prefixed: bool| {
            parse_int_text(text, radix, prefixed).map(|n| n.to_string())
        };
        assert_eq!(parse("1_000_000", 10, false).as_deref(), Some("1000000"));
        assert_eq!(parse("-0x_ff", 16, true), None);
        assert_eq!(parse("-0xf_f", 16, true).as_deref(), Some("-255"));
        assert_eq!(parse("0B101", 2, true).as_deref(), Some("5"));
        assert_eq!(parse("0o17", 8, true).as_deref(), Some("15"));
        assert_eq!(parse("0x10", 10, true), None);
        assert_eq!(parse("0x10", 16, false), None);
        assert_eq!(parse("zz", 36, false).as_deref(), Some("1295"));
        for bad in ["", "-", "_1", "1_", "1__0", "+_1", "1 0", "١"] {
            assert_eq!(parse(bad, 10, false), None, "{bad:?}");
        }
    }
}
