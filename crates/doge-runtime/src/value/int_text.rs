//! Int to and from digit text in sub-quadratic time. `num-bigint`'s own
//! conversions peel one machine word of digits at a time, which is quadratic, so
//! large values split in halves on powers of the radix instead: parsing then
//! only multiplies, and printing divides with a precomputed reciprocal (Barrett
//! reduction), both riding `num-bigint`'s sub-quadratic multiplication.

use bigdecimal::Signed;
use num_bigint::{BigInt, BigUint, Sign};

/// Values up to this many bits print through `num-bigint` directly: below it the
/// quadratic method's small constant wins.
const LEAF_BITS: u64 = 1 << 13;

/// Decimal digits in the smallest power the halving splits on.
const LEAF_DIGITS: usize = 2048;

/// Digit runs up to this length parse through `num-bigint` directly.
const LEAF_PARSE_DIGITS: usize = 4096;

/// Below this many bits a reciprocal is one plain division.
const NEWTON_MIN_BITS: u64 = 1 << 12;

/// Extra bits the half-size reciprocal carries, so one Newton step lands within
/// a few units of the exact value.
const GUARD_BITS: u64 = 32;

/// `radix ** digits`, with `floor(4 ** bits / value)` for dividing by it.
struct Power {
    value: BigInt,
    digits: usize,
    bits: u64,
    reciprocal: BigInt,
}

impl Power {
    fn new(value: BigInt, digits: usize) -> Power {
        let bits = value.bits();
        let reciprocal = floor_reciprocal(&value, bits);
        Power {
            value,
            digits,
            bits,
            reciprocal,
        }
    }

    /// `n` divided by this power, for `0 <= n < value ** 2`. The estimate never
    /// exceeds the true quotient and falls short by at most two.
    fn div_rem(&self, n: &BigInt) -> (BigInt, BigInt) {
        let shifted = n >> (self.bits - 1);
        let mut quotient = (shifted * &self.reciprocal) >> (self.bits + 1);
        let mut remainder = n - &quotient * &self.value;
        while remainder >= self.value {
            remainder -= &self.value;
            quotient += 1u8;
        }
        (quotient, remainder)
    }
}

/// `floor(2 ** (2 * bits) / d)` for a `d` of exactly `bits` bits: the reciprocal
/// of the top half, scaled up, one Newton step, then an exact correction.
fn floor_reciprocal(d: &BigInt, bits: u64) -> BigInt {
    let scale = BigInt::from(1u8) << (2 * bits);
    if bits <= NEWTON_MIN_BITS {
        return scale / d;
    }
    let half = bits / 2 + GUARD_BITS;
    let top = d >> (bits - half);
    let guess = floor_reciprocal(&top, half) << (bits - half);
    let error = &scale - d * &guess;
    let mut x = &guess + ((&guess * error) >> (2 * bits));
    let mut remainder = &scale - d * &x;
    while remainder.is_negative() {
        x -= 1u8;
        remainder += d;
    }
    while &remainder >= d {
        x += 1u8;
        remainder -= d;
    }
    x
}

/// The decimal digits of `n`, with a leading `-` when negative.
pub(crate) fn to_decimal_text(n: &BigInt) -> String {
    if n.bits() <= LEAF_BITS {
        return n.to_string();
    }
    let magnitude = n.abs();
    let mut powers = vec![Power::new(
        BigInt::from(10u8).pow(LEAF_DIGITS as u32),
        LEAF_DIGITS,
    )];
    while let Some(last) = powers.last().filter(|p| 2 * p.bits <= magnitude.bits() + 1) {
        let next = Power::new(&last.value * &last.value, 2 * last.digits);
        powers.push(next);
    }
    let mut out = String::new();
    if n.is_negative() {
        out.push('-');
    }
    write_digits(&magnitude, &powers, 0, &mut out);
    out
}

/// `n < powers.last() ** 2`. A `width` above zero left-pads with zeros: every
/// lower half of a split is exactly as wide as the power it was split on.
fn write_digits(n: &BigInt, powers: &[Power], width: usize, out: &mut String) {
    let Some((power, lower)) = powers.split_last() else {
        let digits = n.to_string();
        out.extend(std::iter::repeat_n('0', width.saturating_sub(digits.len())));
        out.push_str(&digits);
        return;
    };
    if n < &power.value {
        return write_digits(n, lower, width, out);
    }
    let (high, low) = power.div_rem(n);
    write_digits(&high, lower, width.saturating_sub(power.digits), out);
    write_digits(&low, lower, power.digits, out);
}

/// The value of `digits` (each already below `radix`, most significant first),
/// or `None` for an empty run.
pub(crate) fn from_digit_values(digits: &[u8], radix: u32) -> Option<BigUint> {
    if digits.len() <= LEAF_PARSE_DIGITS || radix.is_power_of_two() {
        return BigUint::from_radix_be(digits, radix);
    }
    let mut powers = vec![(
        BigUint::from(radix).pow(LEAF_PARSE_DIGITS as u32),
        LEAF_PARSE_DIGITS,
    )];
    while let Some((value, len)) = powers.last().filter(|(_, len)| 2 * len < digits.len()) {
        let next = (value * value, 2 * len);
        powers.push(next);
    }
    Some(parse_halves(digits, radix, &powers))
}

fn parse_halves(digits: &[u8], radix: u32, powers: &[(BigUint, usize)]) -> BigUint {
    let Some(((power, low_len), lower)) = powers.split_last() else {
        return BigUint::from_radix_be(digits, radix).unwrap_or_default();
    };
    if digits.len() <= *low_len {
        return parse_halves(digits, radix, lower);
    }
    let (high, low) = digits.split_at(digits.len() - low_len);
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
    Some(BigInt::from_biguint(sign, magnitude))
}

fn split_sign(text: &str) -> (Sign, &str) {
    match text.as_bytes().first() {
        Some(b'-') => (Sign::Minus, &text[1..]),
        Some(b'+') => (Sign::Plus, &text[1..]),
        _ => (Sign::Plus, text),
    }
}

fn strip_radix_prefix(text: &str, radix: u32) -> &str {
    let marker = match radix {
        2 => 'b',
        8 => 'o',
        16 => 'x',
        _ => return text,
    };
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some('0'), Some(c)) if c.eq_ignore_ascii_case(&marker) => &text[2..],
        _ => text,
    }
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
    let bytes = text.as_bytes();
    bytes.iter().enumerate().all(|(i, &b)| {
        b != b'_' || (i > 0 && digit(bytes[i - 1]) && bytes.get(i + 1).copied().is_some_and(digit))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pseudo_random_big(bits: u64) -> BigInt {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let words: Vec<u32> = (0..bits / 32)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u32
            })
            .collect();
        BigInt::from_biguint(Sign::Plus, BigUint::new(words))
    }

    #[test]
    fn printing_matches_num_bigint_on_every_size() {
        for bits in [64, 8192, 8256, 40_000, 70_000, 300_000] {
            let n = pseudo_random_big(bits);
            assert_eq!(to_decimal_text(&n), n.to_string(), "{bits} bits");
            assert_eq!(
                to_decimal_text(&-n.clone()),
                (-n).to_string(),
                "-{bits} bits"
            );
        }
        let round = BigInt::from(10u8).pow(LEAF_DIGITS as u32 * 4);
        assert_eq!(to_decimal_text(&round), round.to_string());
        let below = &round - 1u8;
        assert_eq!(to_decimal_text(&below), below.to_string());
    }

    #[test]
    fn reciprocals_are_exact_floors() {
        for bits in [5000u64, 9000, 20_011] {
            let d = pseudo_random_big(bits) | (BigInt::from(1u8) << (bits - 1));
            let b = d.bits();
            let r = floor_reciprocal(&d, b);
            let scale = BigInt::from(1u8) << (2 * b);
            assert!(&r * &d <= scale && (&r + 1u8) * &d > scale, "{bits}");
        }
    }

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
