//! Decimal arithmetic. Everything is exact except a quotient that does not
//! terminate, which keeps [`DIVISION_DIGITS`] significant digits.

use bigdecimal::{BigDecimal, Signed, ToPrimitive, Zero};
use num_bigint::BigInt;

use super::int::{bigint_divmod, int_pow, POWER_HINT, SMALLER_HINT};
use super::size::{
    check_decimal_digits, decimal_power_digits, decimal_product_digits, decimal_sum_digits,
    too_large,
};
use crate::error::DogeResult;
use crate::value::Int;

/// Significant digits a non-terminating Decimal `/` keeps, rounding half to
/// even. A whole part longer than this is kept in full.
pub(crate) const DIVISION_DIGITS: u64 = 100;

pub(super) fn decimal_sum(
    what: &str,
    x: BigDecimal,
    y: BigDecimal,
    op: fn(BigDecimal, BigDecimal) -> BigDecimal,
) -> DogeResult<BigDecimal> {
    check_decimal_digits(decimal_sum_digits(&x, &y), what, SMALLER_HINT)?;
    Ok(op(x, y))
}

pub(super) fn decimal_product(
    what: &str,
    x: &BigDecimal,
    y: &BigDecimal,
) -> DogeResult<BigDecimal> {
    check_decimal_digits(decimal_product_digits(x, y), what, SMALLER_HINT)?;
    Ok(x * y)
}

/// `x / y` for a non-zero `y`: exact when the quotient ends within
/// [`DIVISION_DIGITS`] significant digits, otherwise rounded to that many (or to
/// the whole part, when that is longer), half to even. Checked against the size
/// limit first, since a tiny divisor can make the written quotient enormous.
pub(super) fn decimal_quotient(
    what: &str,
    x: &BigDecimal,
    y: &BigDecimal,
) -> DogeResult<BigDecimal> {
    check_decimal_digits(decimal_sum_digits(x, y), what, SMALLER_HINT)?;
    let (a, a_scale) = x.as_bigint_and_scale();
    let (b, b_scale) = y.as_bigint_and_scale();
    let (numerator, denominator) = (a.abs(), b.abs());
    let base_scale = a_scale - b_scale;
    let leading = digit_count(&numerator) - digit_count(&denominator);
    let extra = (DIVISION_DIGITS as i64 + 1 - leading)
        .max(-base_scale)
        .max(0);
    let shifted = numerator * ten_to(extra);
    let (mut q, r) = bigint_divmod(&shifted, &denominator);
    let mut scale = base_scale + extra;
    if r.is_zero() {
        while scale > base_scale && !q.is_zero() && (&q % 10u8).is_zero() {
            q /= 10u8;
            scale -= 1;
        }
    } else {
        let whole = digit_count(&q) - scale;
        let dropped = (digit_count(&q) - whole.max(DIVISION_DIGITS as i64)).max(0);
        q = round_half_even(&q, &r, &denominator, dropped);
        scale -= dropped;
    }
    if a.is_negative() != b.is_negative() {
        q = -q;
    }
    Ok(BigDecimal::new(q, scale))
}

fn digit_count(n: &BigInt) -> i64 {
    if n.is_zero() {
        0
    } else {
        n.magnitude().to_string().len() as i64
    }
}

fn ten_to(exp: i64) -> BigInt {
    BigInt::from(10u8).pow(u32::try_from(exp).unwrap_or(u32::MAX))
}

/// `q + r / b` (all non-negative, `r < b`) rounded to `dropped` fewer digits.
fn round_half_even(q: &BigInt, r: &BigInt, b: &BigInt, dropped: i64) -> BigInt {
    let unit = ten_to(dropped);
    let (kept, rest) = bigint_divmod(q, &unit);
    let twice = (rest * b + r) * 2u8;
    match twice.cmp(&(unit * b)) {
        std::cmp::Ordering::Greater => kept + 1u8,
        std::cmp::Ordering::Equal if !(&kept % 2u8).is_zero() => kept + 1u8,
        _ => kept,
    }
}

/// Both operands at the larger scale, as integers.
fn aligned(x: &BigDecimal, y: &BigDecimal) -> (BigInt, BigInt, i64) {
    let (a, a_scale) = x.as_bigint_and_scale();
    let (b, b_scale) = y.as_bigint_and_scale();
    let scale = a_scale.max(b_scale);
    let widen = |n: &BigInt, own: i64| n * BigInt::from(10u8).pow((scale - own) as u32);
    (widen(&a, a_scale), widen(&b, b_scale), scale)
}

/// The floored quotient (a whole Decimal) and the remainder with the divisor's
/// sign, both exact. `y` must be non-zero.
pub(super) fn decimal_divmod(
    what: &str,
    x: &BigDecimal,
    y: &BigDecimal,
) -> DogeResult<(BigDecimal, BigDecimal)> {
    check_decimal_digits(decimal_sum_digits(x, y), what, SMALLER_HINT)?;
    let (a, b, scale) = aligned(x, y);
    let (q, r) = bigint_divmod(&a, &b);
    Ok((BigDecimal::new(q, 0), BigDecimal::new(r, scale)))
}

/// Raises the unscaled integer and multiplies the scale, the same value repeated
/// multiplication gives but in logarithmic time.
pub(super) fn decimal_pow(base: &BigDecimal, exp: &Int) -> DogeResult<BigDecimal> {
    if base.is_one_quickcheck() == Some(true) {
        return Ok(BigDecimal::from(1));
    }
    check_decimal_digits(
        decimal_power_digits(base, exp),
        "the result of **",
        POWER_HINT,
    )?;
    let (unscaled, scale) = base.as_bigint_and_scale();
    let digits = int_pow(&Int::from(&*unscaled), exp)?;
    let scale = if scale == 0 {
        0
    } else {
        exp.to_i64()
            .and_then(|e| scale.checked_mul(e))
            .ok_or_else(|| too_large("the result of **", POWER_HINT))?
    };
    Ok(BigDecimal::new(digits.to_bigint(), scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> BigDecimal {
        text.parse().unwrap()
    }

    fn quotient(x: &str, y: &str) -> String {
        decimal_quotient("q", &dec(x), &dec(y)).unwrap().to_string()
    }

    #[test]
    fn a_terminating_quotient_is_exact_and_short() {
        assert_eq!(quotient("1", "4"), "0.25");
        assert_eq!(quotient("6", "2"), "3");
        assert_eq!(quotient("1.0", "0.5"), "2");
        assert_eq!(quotient("7.50", "2"), "3.75");
        assert_eq!(quotient("-1", "8"), "-0.125");
        assert_eq!(quotient("0", "7"), "0");
    }

    #[test]
    fn a_repeating_quotient_keeps_one_hundred_significant_digits() {
        let third = quotient("1", "3");
        assert_eq!(third, format!("0.{}", "3".repeat(100)));
        let two_thirds = quotient("-2", "3");
        assert_eq!(two_thirds, format!("-0.{}7", "6".repeat(99)));
        let small = quotient("1", "3000");
        assert_eq!(small, format!("0.000{}", "3".repeat(100)));
        let whole = format!("1{}", "0".repeat(150));
        let big = quotient(&whole, "3");
        assert_eq!(big, "3".repeat(150));
    }

    #[test]
    fn floor_division_and_remainder_are_exact_at_any_size() {
        let x = dec(&format!("1{}.5", "0".repeat(200)));
        let y = dec("3");
        let (q, r) = decimal_divmod("d", &x, &y).unwrap();
        assert_eq!(&q * &y + &r, x);
        assert!(r >= BigDecimal::zero() && r < y);
        let (q, r) = decimal_divmod("d", &dec("-7.5"), &dec("2")).unwrap();
        assert_eq!(
            (q.to_string(), r.to_string()),
            ("-4".to_string(), "0.5".to_string())
        );
        let (_, r) = decimal_divmod("d", &dec("7.50"), &dec("-2")).unwrap();
        assert_eq!(r.to_string(), "-0.50");
    }

    #[test]
    fn decimal_powers_match_repeated_multiplication_exactly() {
        for base in [
            "1.10", "-1.5", "0.0", "0", "1", "1.00", "-1", "2.5", "0.5", "1e3",
        ] {
            let exact = dec(base);
            for exp in [0u32, 1, 2, 3, 7] {
                let mut repeated = BigDecimal::from(1);
                for _ in 0..exp {
                    repeated *= &exact;
                }
                let got = decimal_pow(&exact, &Int::from(exp)).unwrap();
                assert_eq!(got.as_bigint_and_scale(), repeated.as_bigint_and_scale());
            }
        }
        assert_eq!(
            decimal_pow(&dec("1.10"), &Int::from(2))
                .unwrap()
                .to_string(),
            "1.2100"
        );
    }
}
