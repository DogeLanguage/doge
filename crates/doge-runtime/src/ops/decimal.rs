//! Decimal arithmetic. Everything is exact except a quotient that does not
//! terminate, which keeps [`DIVISION_DIGITS`] significant digits.

use bigdecimal::{BigDecimal, Signed, ToPrimitive, Zero};
use num_bigint::BigInt;

use super::arith::div_by_zero;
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
const DIVISION_DIGITS_I64: i64 = DIVISION_DIGITS as i64;
/// One digit past [`DIVISION_DIGITS`] decides the rounding.
const KEPT_DIGITS: i64 = DIVISION_DIGITS_I64 + 1;

pub(super) fn decimal_sum(
    what: &str,
    x: BigDecimal,
    y: BigDecimal,
    op: fn(BigDecimal, BigDecimal) -> BigDecimal,
) -> DogeResult<BigDecimal> {
    check_decimal_digits(decimal_sum_digits(&x, &y), what, SMALLER_HINT)?;
    Ok(op(x, y))
}

/// Exact at the sum of the operands' scales, which bigdecimal's own `*` drops
/// when either side is one.
pub(super) fn decimal_product(
    what: &str,
    x: &BigDecimal,
    y: &BigDecimal,
) -> DogeResult<BigDecimal> {
    check_decimal_digits(decimal_product_digits(x, y), what, SMALLER_HINT)?;
    let (a, a_scale) = x.as_bigint_and_scale();
    let (b, b_scale) = y.as_bigint_and_scale();
    Ok(BigDecimal::new(&*a * &*b, a_scale.saturating_add(b_scale)))
}

/// `x / y`: exact when the quotient ends within [`DIVISION_DIGITS`] significant
/// digits, otherwise rounded to that many (or to the whole part, when that is
/// longer), half to even. Checked against the size limit first, since a tiny
/// divisor can make the written quotient enormous. A zero `y` is a catchable
/// `DivisionByZero`.
pub(super) fn decimal_quotient(x: &BigDecimal, y: &BigDecimal) -> DogeResult<BigDecimal> {
    check_decimal_digits(decimal_sum_digits(x, y), "the result of /", SMALLER_HINT)?;
    let (a, a_scale) = x.as_bigint_and_scale();
    let (b, b_scale) = y.as_bigint_and_scale();
    let (numerator, denominator) = (a.abs(), b.abs());
    // The size check bounds every scale and digit count far inside an i64.
    let base_scale = a_scale.saturating_sub(b_scale);
    let leading = digit_count(&numerator).saturating_sub(digit_count(&denominator));
    let extra = KEPT_DIGITS
        .saturating_sub(leading)
        .max(base_scale.saturating_neg())
        .max(0);
    let shifted = numerator * ten_to(extra);
    let (mut q, r) = bigint_divmod(&shifted, &denominator).ok_or_else(|| div_by_zero("/"))?;
    let mut scale = base_scale.saturating_add(extra);
    if r.is_zero() {
        while scale > base_scale && !q.is_zero() && (&q % 10u8).is_zero() {
            q /= 10u8;
            scale = scale.saturating_sub(1);
        }
    } else {
        let whole = digit_count(&q).saturating_sub(scale);
        let dropped = digit_count(&q)
            .saturating_sub(whole.max(DIVISION_DIGITS_I64))
            .max(0);
        q = round_half_even(&q, &r, &denominator, dropped);
        scale = scale.saturating_sub(dropped);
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
    let (kept, rest) = (q / &unit, q % &unit);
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
    let widen = |n: &BigInt, own: i64| n * ten_to(scale.saturating_sub(own));
    (widen(&a, a_scale), widen(&b, b_scale), scale)
}

/// The floored quotient (a whole Decimal) and the remainder with the divisor's
/// sign, both exact; `sym` is the operator. A zero `y` is a catchable
/// `DivisionByZero`.
pub(super) fn decimal_divmod(
    sym: &str,
    x: &BigDecimal,
    y: &BigDecimal,
) -> DogeResult<(BigDecimal, BigDecimal)> {
    let what = format!("the result of {sym}");
    check_decimal_digits(decimal_sum_digits(x, y), &what, SMALLER_HINT)?;
    let (a, b, scale) = aligned(x, y);
    let (q, r) = bigint_divmod(&a, &b).ok_or_else(|| div_by_zero(sym))?;
    Ok((BigDecimal::new(q, 0), BigDecimal::new(r, scale)))
}

/// Raises the unscaled integer and multiplies the scale, the same value repeated
/// multiplication gives but in logarithmic time.
pub(super) fn decimal_pow(base: &BigDecimal, exp: &Int) -> DogeResult<BigDecimal> {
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
    use crate::error::ErrorKind;

    fn dec(text: &str) -> BigDecimal {
        text.parse().unwrap()
    }

    fn quotient(x: &str, y: &str) -> String {
        decimal_quotient(&dec(x), &dec(y)).unwrap().to_string()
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

    #[test]
    fn a_product_has_the_sum_of_the_scales_even_with_a_one() {
        let product =
            |x: &BigDecimal, y: &BigDecimal| decimal_product("p", x, y).unwrap().to_string();
        let int_one = Int::from(1).to_decimal();
        assert_eq!(product(&dec("1"), &dec("2.50")), "2.50");
        assert_eq!(product(&dec("2.50"), &dec("1")), "2.50");
        assert_eq!(product(&int_one, &dec("2.50")), "2.50");
        assert_eq!(product(&dec("2.50"), &int_one), "2.50");
        assert_eq!(product(&dec("1.00"), &dec("2.50")), "2.5000");
        assert_eq!(product(&dec("1.00"), &dec("1.00")), "1.0000");
        assert_eq!(product(&dec("-1.00"), &dec("1")), "-1.00");
        let zero = decimal_product("p", &dec("5.00"), &dec("0")).unwrap();
        assert_eq!(zero.as_bigint_and_scale().1, 2);
    }

    #[test]
    fn a_scaled_one_to_a_huge_power_overflows_where_plus_or_minus_one_does_not() {
        let huge = Int::from(1_000_000_000_000i64);
        for base in ["1.00", "1.0", "-1.00"] {
            let err = decimal_pow(&dec(base), &huge).unwrap_err();
            assert_eq!(err.kind, ErrorKind::Overflow, "{base}");
        }
        for (base, want) in [("1", "1"), ("-1", "1"), ("1e0", "1")] {
            let got = decimal_pow(&dec(base), &huge).unwrap();
            assert_eq!(got.as_bigint_and_scale(), dec(want).as_bigint_and_scale());
        }
        let odd = Int::from(1_000_000_000_001i64);
        assert_eq!(decimal_pow(&dec("-1"), &odd).unwrap().to_string(), "-1");
        assert_eq!(
            decimal_pow(&dec("1.00"), &Int::from(1))
                .unwrap()
                .to_string(),
            "1.00"
        );
    }
}
