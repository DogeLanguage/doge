//! The `Decimal` payload: an unscaled integer and a scale, worth
//! `unscaled × 10^-scale`. The scale is part of what Doge shows (`dec("0.10")`
//! prints `0.10`), so a computed result's scale is chosen in `ops/decimal.rs`
//! alone, by the rules of SYNTAX.md §3; this module builds only Decimals whose
//! scale their source fixes. `bigdecimal` reads text and converts to and from
//! `f64` here and nowhere else: its arithmetic picks scales by its own rules.

use std::cmp::Ordering;
use std::fmt;

use bigdecimal::{BigDecimal, FromPrimitive, ToPrimitive};
use num_bigint::{BigInt, BigUint, Sign};
use num_traits::{Signed, Zero};

use super::Int;

#[derive(Clone, Debug)]
pub struct Decimal {
    unscaled: BigInt,
    scale: i64,
}

impl Decimal {
    /// The one constructor with a free scale, for `ops/decimal.rs`, which
    /// decides every computed scale.
    pub(crate) fn from_parts(unscaled: BigInt, scale: i64) -> Decimal {
        Decimal { unscaled, scale }
    }

    pub fn unscaled(&self) -> &BigInt {
        &self.unscaled
    }

    pub fn scale(&self) -> i64 {
        self.scale
    }

    pub fn is_zero(&self) -> bool {
        self.unscaled.is_zero()
    }

    pub fn is_negative(&self) -> bool {
        self.unscaled.is_negative()
    }

    /// `text` at its written scale (`1.50` has scale 2, `1.5e3` scale -2), or
    /// `None` when it is not a decimal number.
    pub fn parse(text: &str) -> Option<Decimal> {
        text.parse::<BigDecimal>().ok().map(Decimal::from)
    }

    /// The shortest decimal that reads back as `f`, the digits `bark` shows, so
    /// `0.1` gives exactly `0.1`. `None` for a NaN or an infinity.
    pub fn from_shortest_float(f: f64) -> Option<Decimal> {
        Decimal::parse(&format!("{f}"))
    }

    /// Exactly the binary fraction `f` holds, for comparing against a Float.
    pub fn exact_from_f64(f: f64) -> Option<Decimal> {
        BigDecimal::from_f64(f).map(Decimal::from)
    }

    /// The nearest `f64`; an infinity when the value is past its range.
    pub fn to_f64(&self) -> Option<f64> {
        BigDecimal::new(self.unscaled.clone(), self.scale).to_f64()
    }

    pub fn is_integer(&self) -> bool {
        self.scale <= 0 || (&self.unscaled % ten_to(self.scale)).is_zero()
    }
}

/// `10^exp` for a non-negative `exp`; the size limit keeps every caller's
/// exponent far inside a `u32`.
pub(crate) fn ten_to(exp: i64) -> BigInt {
    BigInt::from(10u8).pow(u32::try_from(exp).unwrap_or(u32::MAX))
}

impl From<BigDecimal> for Decimal {
    fn from(d: BigDecimal) -> Decimal {
        let (unscaled, scale) = d.into_bigint_and_scale();
        Decimal { unscaled, scale }
    }
}

/// Scale 0, as every Int operand.
impl From<&Int> for Decimal {
    fn from(n: &Int) -> Decimal {
        Decimal {
            unscaled: n.to_bigint(),
            scale: 0,
        }
    }
}

impl From<i64> for Decimal {
    fn from(n: i64) -> Decimal {
        Decimal {
            unscaled: BigInt::from(n),
            scale: 0,
        }
    }
}

/// By value: `0.10` equals `0.1`.
impl Ord for Decimal {
    fn cmp(&self, other: &Decimal) -> Ordering {
        let sign = self.unscaled.sign();
        let by_sign = sign.cmp(&other.unscaled.sign());
        if by_sign != Ordering::Equal || sign == Sign::NoSign {
            return by_sign;
        }
        let by_magnitude = magnitude_cmp(
            self.unscaled.magnitude(),
            self.scale,
            other.unscaled.magnitude(),
            other.scale,
        );
        if sign == Sign::Minus {
            by_magnitude.reverse()
        } else {
            by_magnitude
        }
    }
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Decimal) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Decimal {
    fn eq(&self, other: &Decimal) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Decimal {}

/// `a × 10^-a_scale` against `b × 10^-b_scale`, both non-zero. Aligning the
/// scales would build a number as long as their difference, so the leading
/// digits' positions settle it first, and the two are only aligned when those
/// lie close, where the aligned number is about as long as the longer operand.
fn magnitude_cmp(a: &BigUint, a_scale: i64, b: &BigUint, b_scale: i64) -> Ordering {
    if a_scale == b_scale {
        return a.cmp(b);
    }
    let (a_low, a_high) = leading_digit_bounds(a, a_scale);
    let (b_low, b_high) = leading_digit_bounds(b, b_scale);
    if a_high < b_low {
        return Ordering::Less;
    }
    if b_high < a_low {
        return Ordering::Greater;
    }
    let scale = a_scale.max(b_scale);
    let widen = |n: &BigUint, own: i64| BigInt::from(n.clone()) * ten_to(scale.saturating_sub(own));
    widen(a, a_scale).cmp(&widen(b, b_scale))
}

/// Bounds on the power of ten of `n × 10^-scale`'s leading digit, from the bit
/// length of `n` (non-zero): log10(2) lies between 0.30102 and 0.30103.
fn leading_digit_bounds(n: &BigUint, scale: i64) -> (i128, i128) {
    let bits = i128::from(n.bits());
    let scale = i128::from(scale);
    let low = bits.saturating_sub(1).saturating_mul(30_102) / 100_000;
    let high = bits.saturating_mul(30_103) / 100_000;
    (low.saturating_sub(scale), high.saturating_sub(scale))
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        crate::display::write_decimal(f, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> Decimal {
        Decimal::parse(text).expect("a decimal literal")
    }

    fn parts(text: &str) -> (BigInt, i64) {
        let d = dec(text);
        (d.unscaled, d.scale)
    }

    #[test]
    fn parsing_keeps_the_written_scale() {
        assert_eq!(parts("1.50"), (BigInt::from(150), 2));
        assert_eq!(parts("0.00"), (BigInt::from(0), 2));
        assert_eq!(parts("1.5e3"), (BigInt::from(15), -2));
        assert_eq!(parts("-0.001"), (BigInt::from(-1), 3));
        assert_eq!(Decimal::parse("woof"), None);
    }

    #[test]
    fn an_int_and_a_shortest_float_keep_their_own_scale() {
        let int = Decimal::from(&Int::from(-7));
        assert_eq!((int.unscaled, int.scale), (BigInt::from(-7), 0));
        let float = Decimal::from_shortest_float(0.1).expect("finite");
        assert_eq!((float.unscaled, float.scale), (BigInt::from(1), 1));
        assert_eq!(Decimal::from_shortest_float(f64::NAN), None);
        assert_eq!(Decimal::from_shortest_float(f64::INFINITY), None);
    }

    #[test]
    fn ordering_is_by_value_whatever_the_scales() {
        assert_eq!(dec("0.10"), dec("0.1"));
        assert_eq!(dec("1e3"), dec("1000.000"));
        assert_eq!(dec("0"), dec("-0.00"));
        assert!(dec("-2") < dec("-1.99"));
        assert!(dec("0.999") < dec("1"));
        assert!(dec("1e-30") > dec("0"));
        assert!(dec("-1e-30") < dec("0"));
        assert_eq!(dec("12.5"), dec("1.25e1"));
        assert!(dec("99") < dec("1e2"));
        assert!(dec("100") > dec("99.999999999999999999999"));
    }

    #[test]
    fn far_apart_exponents_compare_without_building_the_gap() {
        assert!(dec("1e-9000000") < dec("1e9000000"));
        assert!(dec("-1e9000000") < dec("-1e-9000000"));
        assert!(dec("5e9000000") > dec("4.9999e9000000"));
    }

    #[test]
    fn integer_checks_ignore_trailing_zeros() {
        assert!(dec("5.00").is_integer());
        assert!(!dec("5.01").is_integer());
        assert!(dec("1e3").is_integer());
    }

    #[test]
    fn float_conversions_round_trip() {
        for f in [0.1, -2.5, 1e300, 5e-324, 123456.789] {
            let exact = Decimal::exact_from_f64(f).expect("finite");
            assert_eq!(exact.to_f64(), Some(f));
            let shortest = Decimal::from_shortest_float(f).expect("finite");
            assert_eq!(shortest.to_f64(), Some(f));
        }
        assert!(Decimal::exact_from_f64(0.1).expect("finite") != dec("0.1"));
    }
}
