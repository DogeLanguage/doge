//! Decimal arithmetic, and the one place a computed Decimal's scale is chosen,
//! by the rules of SYNTAX.md §3: `+`, `-` and `%` keep the larger operand
//! scale, `*` adds the scales, `x ** n` has n times x's, `//` is whole, `/`
//! follows [`decimal_quotient`], and rounding lands on the scale asked for.
//! Everything is exact except a quotient that does not terminate, which keeps
//! [`DIVISION_DIGITS`] significant digits.

use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};

use super::arith::div_by_zero;
use super::int::{bigint_divmod, int_pow, POWER_HINT, SMALLER_HINT};
use super::size::{
    check_decimal_digits, decimal_power_digits, decimal_product_digits, decimal_sum_digits,
    too_large,
};
use crate::error::DogeResult;
use crate::value::{ten_to, Decimal, Int};

/// Significant digits a non-terminating Decimal `/` keeps, rounding half to
/// even. A whole part longer than this is kept in full.
pub(crate) const DIVISION_DIGITS: u64 = 100;
const DIVISION_DIGITS_I64: i64 = DIVISION_DIGITS as i64;
/// One digit past [`DIVISION_DIGITS`] decides the rounding.
const KEPT_DIGITS: i64 = DIVISION_DIGITS_I64 + 1;

/// How rounding settles the digits it drops.
#[derive(Clone, Copy)]
pub(crate) enum Rounding {
    /// Half away from zero.
    HalfUp,
    HalfEven,
    Floor,
    Ceiling,
    /// Toward zero.
    Down,
}

pub(super) fn decimal_sum(x: &Decimal, y: &Decimal) -> DogeResult<Decimal> {
    check_decimal_digits(decimal_sum_digits(x, y), "the result of +", SMALLER_HINT)?;
    let (a, b, scale) = aligned(x, y);
    Ok(Decimal::from_parts(a + b, scale))
}

pub(super) fn decimal_difference(x: &Decimal, y: &Decimal) -> DogeResult<Decimal> {
    check_decimal_digits(decimal_sum_digits(x, y), "the result of -", SMALLER_HINT)?;
    let (a, b, scale) = aligned(x, y);
    Ok(Decimal::from_parts(a - b, scale))
}

pub(super) fn decimal_product(x: &Decimal, y: &Decimal) -> DogeResult<Decimal> {
    check_decimal_digits(
        decimal_product_digits(x, y),
        "the result of *",
        SMALLER_HINT,
    )?;
    Ok(Decimal::from_parts(
        x.unscaled() * y.unscaled(),
        x.scale().saturating_add(y.scale()),
    ))
}

pub(crate) fn decimal_neg(x: &Decimal) -> Decimal {
    Decimal::from_parts(-x.unscaled(), x.scale())
}

pub(crate) fn decimal_abs(x: &Decimal) -> Decimal {
    Decimal::from_parts(x.unscaled().abs(), x.scale())
}

/// `x / y`: exact when the quotient ends within [`DIVISION_DIGITS`] significant
/// digits, at the shortest scale no smaller than `x`'s minus `y`'s; otherwise
/// rounded to that many digits (or to the whole part, when that is longer),
/// half to even. Checked against the size limit first, since a tiny divisor can
/// make the written quotient enormous. A zero `y` is a catchable
/// `DivisionByZero`.
pub(super) fn decimal_quotient(x: &Decimal, y: &Decimal) -> DogeResult<Decimal> {
    check_decimal_digits(decimal_sum_digits(x, y), "the result of /", SMALLER_HINT)?;
    let (a, a_scale) = (x.unscaled(), x.scale());
    let (b, b_scale) = (y.unscaled(), y.scale());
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
    if q.is_zero() {
        scale = base_scale;
    } else if r.is_zero() {
        while scale > base_scale && (&q % 10u8).is_zero() {
            q /= 10u8;
            scale = scale.saturating_sub(1);
        }
    } else {
        let whole = digit_count(&q).saturating_sub(scale);
        let dropped = digit_count(&q)
            .saturating_sub(whole.max(DIVISION_DIGITS_I64))
            .max(0);
        q = round_ratio(
            &shifted,
            &(denominator * ten_to(dropped)),
            Rounding::HalfEven,
        );
        scale = scale.saturating_sub(dropped);
    }
    if a.is_negative() != b.is_negative() {
        q = -q;
    }
    Ok(Decimal::from_parts(q, scale))
}

/// The floored quotient (a whole Decimal) and the remainder with the divisor's
/// sign, both exact; `sym` is the operator. A zero `y` is a catchable
/// `DivisionByZero`.
pub(super) fn decimal_divmod(
    sym: &str,
    x: &Decimal,
    y: &Decimal,
) -> DogeResult<(Decimal, Decimal)> {
    let what = format!("the result of {sym}");
    check_decimal_digits(decimal_sum_digits(x, y), &what, SMALLER_HINT)?;
    let (a, b, scale) = aligned(x, y);
    let (q, r) = bigint_divmod(&a, &b).ok_or_else(|| div_by_zero(sym))?;
    Ok((Decimal::from_parts(q, 0), Decimal::from_parts(r, scale)))
}

/// Raises the unscaled integer and multiplies the scale, the same value and
/// scale repeated multiplication gives but in logarithmic time.
pub(super) fn decimal_pow(base: &Decimal, exp: &Int) -> DogeResult<Decimal> {
    check_decimal_digits(
        decimal_power_digits(base, exp),
        "the result of **",
        POWER_HINT,
    )?;
    let digits = int_pow(&Int::from(base.unscaled()), exp)?;
    let scale = if base.scale() == 0 {
        0
    } else {
        exp.to_i64()
            .and_then(|e| base.scale().checked_mul(e))
            .ok_or_else(|| too_large("the result of **", POWER_HINT))?
    };
    Ok(Decimal::from_parts(digits.to_bigint(), scale))
}

/// `x` at exactly `scale`: dropped digits settle by `mode`, added places are
/// zeros. Adding places multiplies, so a caller bounds how many it asks for.
pub(crate) fn round_to_scale(x: &Decimal, scale: i64, mode: Rounding) -> Decimal {
    let unscaled = x.unscaled();
    let drop = x.scale().saturating_sub(scale);
    if unscaled.is_zero() {
        return Decimal::from_parts(BigInt::zero(), scale);
    }
    if drop <= 0 {
        let widened = unscaled * ten_to(drop.saturating_neg());
        return Decimal::from_parts(widened, scale);
    }
    // A value below a tenth of the last kept place rounds without dividing by
    // a power of ten as long as the drop.
    let most_digits = i64::try_from(unscaled.bits().saturating_mul(30_103) / 100_000)
        .unwrap_or(i64::MAX)
        .saturating_add(1);
    let rounded = if drop > most_digits.saturating_add(1) {
        match mode {
            Rounding::Floor if unscaled.is_negative() => BigInt::from(-1),
            Rounding::Ceiling if unscaled.is_positive() => BigInt::from(1),
            _ => BigInt::zero(),
        }
    } else {
        round_ratio(unscaled, &ten_to(drop), mode)
    };
    Decimal::from_parts(rounded, scale)
}

/// `x` rounded half away from zero to `digits` places after the point (before
/// it, when negative), never written with an exponent: places `x` lacks are
/// not added, and a negative `digits` leaves a whole number.
pub(crate) fn round_places(x: &Decimal, digits: i64) -> Decimal {
    if digits >= x.scale() {
        return x.clone();
    }
    let rounded = round_to_scale(x, digits, Rounding::HalfUp);
    if digits < 0 {
        round_to_scale(&rounded, 0, Rounding::HalfUp)
    } else {
        rounded
    }
}

/// `n / d` (`d` positive) rounded to a whole number by `mode`.
fn round_ratio(n: &BigInt, d: &BigInt, mode: Rounding) -> BigInt {
    let Some((q, r)) = bigint_divmod(n, d) else {
        return BigInt::zero();
    };
    if r.is_zero() {
        return q;
    }
    let up = match mode {
        Rounding::Floor => false,
        Rounding::Ceiling => true,
        Rounding::Down => q.is_negative(),
        Rounding::HalfUp | Rounding::HalfEven => {
            let twice = &r * 2u8;
            match twice.cmp(d) {
                std::cmp::Ordering::Greater => true,
                std::cmp::Ordering::Less => false,
                std::cmp::Ordering::Equal => match mode {
                    Rounding::HalfUp => !q.is_negative(),
                    _ => (&q % 2u8) != BigInt::zero(),
                },
            }
        }
    };
    if up {
        q + 1u8
    } else {
        q
    }
}

fn digit_count(n: &BigInt) -> i64 {
    if n.is_zero() {
        0
    } else {
        n.magnitude().to_string().len() as i64
    }
}

/// Both operands at the larger scale, as integers.
fn aligned(x: &Decimal, y: &Decimal) -> (BigInt, BigInt, i64) {
    let scale = x.scale().max(y.scale());
    let widen = |d: &Decimal| d.unscaled() * ten_to(scale.saturating_sub(d.scale()));
    (widen(x), widen(y), scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn dec(text: &str) -> Decimal {
        Decimal::parse(text).expect("a decimal literal")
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
        let back = decimal_sum(&decimal_product(&q, &y).unwrap(), &r).unwrap();
        assert_eq!(back, x);
        assert!(r >= Decimal::from(0) && r < y);
        let (q, r) = decimal_divmod("d", &dec("-7.5"), &dec("2")).unwrap();
        assert_eq!(
            (q.to_string(), r.to_string()),
            ("-4".to_string(), "0.5".to_string())
        );
        let (_, r) = decimal_divmod("d", &dec("7.50"), &dec("-2")).unwrap();
        assert_eq!(r.to_string(), "-0.50");
    }

    /// The rule, case by case, with zeros and ones at a scale of their own,
    /// where an arithmetic library is most tempted to take a shortcut.
    #[test]
    fn every_operation_picks_its_scale_by_the_rule() {
        type Op = fn(&Decimal, &Decimal) -> DogeResult<Decimal>;
        let modulo: Op = |x, y| decimal_divmod("%", x, y).map(|(_, r)| r);
        let floor_div: Op = |x, y| decimal_divmod("//", x, y).map(|(q, _)| q);
        let cases: [(&str, Op, &str, &str, &str); 27] = [
            ("+", decimal_sum, "2.5", "0.00", "2.50"),
            ("+", decimal_sum, "0.00", "2.5", "2.50"),
            ("+", decimal_sum, "0", "0.00", "0.00"),
            ("+", decimal_sum, "1.00", "1", "2.00"),
            ("+", decimal_sum, "1e3", "0.001", "1000.001"),
            ("-", decimal_difference, "2.5", "0.00", "2.50"),
            ("-", decimal_difference, "0.00", "2.5", "-2.50"),
            ("-", decimal_difference, "0", "0.000", "0.000"),
            ("-", decimal_difference, "0.000", "0", "0.000"),
            ("-", decimal_difference, "2.50", "2.5", "0.00"),
            ("*", decimal_product, "2.50", "1", "2.50"),
            ("*", decimal_product, "1", "2.50", "2.50"),
            ("*", decimal_product, "1.00", "2.50", "2.5000"),
            ("*", decimal_product, "1.00", "1.00", "1.0000"),
            ("*", decimal_product, "-1.00", "1", "-1.00"),
            ("*", decimal_product, "5.00", "0", "0.00"),
            ("*", decimal_product, "0.00", "0.0", "0.000"),
            ("*", decimal_product, "1e3", "0.001", "1"),
            ("%", modulo, "7.50", "2", "1.50"),
            ("%", modulo, "0.00", "3", "0.00"),
            ("%", modulo, "7", "2.5", "2.0"),
            ("//", floor_div, "7.50", "2", "3"),
            ("//", floor_div, "0.00", "3", "0"),
            ("/", decimal_quotient, "2.50", "1", "2.50"),
            ("/", decimal_quotient, "1.00", "1", "1.00"),
            ("/", decimal_quotient, "2.50", "1.00", "2.5"),
            ("/", decimal_quotient, "0.00", "5", "0.00"),
        ];
        for (sym, op, x, y, want) in cases {
            let got = op(&dec(x), &dec(y)).unwrap().to_string();
            assert_eq!(got, want, "{x} {sym} {y}");
        }
        for (base, exp, want) in [
            ("1.00", 2u32, "1.0000"),
            ("1.0", 0, "1"),
            ("0.00", 2, "0.0000"),
            ("2.50", 1, "2.50"),
            ("-1.00", 3, "-1.000000"),
            ("1e3", 2, "1000000"),
        ] {
            let got = decimal_pow(&dec(base), &Int::from(exp))
                .unwrap()
                .to_string();
            assert_eq!(got, want, "{base} ** {exp}");
        }
        assert_eq!(decimal_neg(&dec("2.50")).to_string(), "-2.50");
        assert_eq!(decimal_neg(&dec("0.00")).to_string(), "0.00");
        assert_eq!(decimal_abs(&dec("-2.50")).to_string(), "2.50");
    }

    #[test]
    fn rounding_lands_on_the_asked_scale_even_at_zero() {
        for (x, digits, want) in [
            ("0.0001", 2, "0.00"),
            ("0.001", 2, "0.00"),
            ("-0.0001", 2, "0.00"),
            ("2.675", 2, "2.68"),
            ("-2.675", 2, "-2.68"),
            ("2.5", 5, "2.5"),
            ("1234.5", -2, "1200"),
            ("0.4", -3, "0"),
            ("1e-40", 2, "0.00"),
        ] {
            let got = round_places(&dec(x), digits).to_string();
            assert_eq!(got, want, "round({x}, {digits})");
        }
        let whole = |x: &str, mode| round_to_scale(&dec(x), 0, mode).to_string();
        assert_eq!(whole("-0.0001", Rounding::Floor), "-1");
        assert_eq!(whole("0.0001", Rounding::Ceiling), "1");
        assert_eq!(whole("-1e-50", Rounding::Floor), "-1");
        assert_eq!(whole("1e-50", Rounding::Ceiling), "1");
        assert_eq!(whole("1e-50", Rounding::HalfUp), "0");
        assert_eq!(whole("-7.9", Rounding::Down), "-7");
        assert_eq!(whole("2.5", Rounding::HalfEven), "2");
        assert_eq!(whole("3.5", Rounding::HalfEven), "4");
        assert_eq!(whole("-2.5", Rounding::HalfUp), "-3");
        assert_eq!(whole("1e3", Rounding::Floor), "1000");
    }

    #[test]
    fn decimal_powers_match_repeated_multiplication_exactly() {
        for base in [
            "1.10", "-1.5", "0.0", "0", "1", "1.00", "-1", "2.5", "0.5", "1e3",
        ] {
            let exact = dec(base);
            for exp in [0u32, 1, 2, 3, 7] {
                let mut repeated = Decimal::from(1);
                for _ in 0..exp {
                    repeated = decimal_product(&repeated, &exact).unwrap();
                }
                let got = decimal_pow(&exact, &Int::from(exp)).unwrap();
                assert_eq!(
                    (got.unscaled(), got.scale()),
                    (repeated.unscaled(), repeated.scale()),
                    "{base} ** {exp}"
                );
            }
        }
    }

    #[test]
    fn a_scaled_one_to_a_huge_power_overflows_where_plus_or_minus_one_does_not() {
        let huge = Int::from(1_000_000_000_000i64);
        for base in ["1.00", "1.0", "-1.00"] {
            let err = decimal_pow(&dec(base), &huge).unwrap_err();
            assert_eq!(err.kind, ErrorKind::Overflow, "{base}");
        }
        for base in ["1", "-1", "1e0"] {
            let got = decimal_pow(&dec(base), &huge).unwrap();
            assert_eq!((got.unscaled(), got.scale()), (&BigInt::from(1), 0));
        }
        let odd = Int::from(1_000_000_000_001i64);
        assert_eq!(decimal_pow(&dec("-1"), &odd).unwrap().to_string(), "-1");
    }
}
