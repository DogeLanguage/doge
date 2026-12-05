//! Where an exact Int meets Float math. An Int past the largest Float is never
//! rounded to infinity: Int quotients and negative Int powers are computed
//! exactly and rounded once, and any other mix is a catchable `Overflow`.

use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};

use super::arith::div_by_zero;
use super::as_f64;
use crate::args::past_largest_float;
use crate::error::{DogeError, DogeResult};
use crate::value::{Int, Value};

/// Every Int up to this magnitude is exactly a Float, so one Float division of
/// two such Ints is already the correctly rounded quotient.
const EXACT_FLOAT_INT: i64 = 1 << 53;

/// Bits in a Float's significand, counting the implicit leading one.
const SIGNIFICAND_BITS: i64 = 53;

/// The scaled quotient keeps two bits past the significand: a rounding bit and
/// one more, so a remainder below them only decides ties.
const QUOTIENT_BITS: i64 = SIGNIFICAND_BITS + 2;

const EXP_BIAS: i64 = 1023;

const MIX_HINT: &str = "make the Float a Decimal with dec() to keep the math exact";

const QUOTIENT_HINT: &str = "use // for a whole-number result, or dec() for an exact Decimal";
const MAX_EXP: i64 = EXP_BIAS;
const MIN_NORMAL_EXP: i64 = 1 - EXP_BIAS;
const MIN_SUBNORMAL_EXP: i64 = MIN_NORMAL_EXP - SIGNIFICAND_BITS + 1;

/// A power of at least `2^this` has a reciprocal that rounds to zero.
const RECIPROCAL_ROUNDS_TO_ZERO_BITS: u64 = MIN_SUBNORMAL_EXP.unsigned_abs() + 2;

/// Both operands as Floats for an operator mixing Ints and Floats, or `None`
/// when either is not one of those. Always inlined: left to the optimizer it can
/// end up a call on every mixed operation, which costs about half again.
#[inline(always)]
pub(super) fn float_operands(sym: &str, a: &Value, b: &Value) -> DogeResult<Option<(f64, f64)>> {
    let (Some(x), Some(y)) = (as_f64(a), as_f64(b)) else {
        return Ok(None);
    };
    let unrepresentable = |v: &Value, f: f64| matches!(v, Value::Int(_)) && f.is_infinite();
    if unrepresentable(a, x) || unrepresentable(b, y) {
        return Err(int_past_float(sym, a, b));
    }
    Ok(Some((x, y)))
}

#[cold]
#[inline(never)]
fn int_past_float(sym: &str, a: &Value, b: &Value) -> DogeError {
    let err = DogeError::overflow(format!(
        "cannot {sym} {} and {}: {}, so it cannot mix with a Float",
        a.describe(),
        b.describe(),
        past_largest_float("the Int")
    ));
    if sym == "**" {
        err
    } else {
        err.with_hint(MIX_HINT)
    }
}

/// `x / y`, rounded once to the nearest Float. A zero `y` is a catchable
/// `DivisionByZero`, a quotient past the largest Float a catchable `Overflow`.
pub(super) fn int_quotient(x: &Int, y: &Int) -> DogeResult<f64> {
    if y.is_zero() {
        return Err(div_by_zero("/"));
    }
    if let (Some(a), Some(b)) = (x.small(), y.small()) {
        if let Some(q) = machine_quotient(a, b) {
            return Ok(q);
        }
    }
    exact_quotient(&x.big(), &y.big()).ok_or_else(|| {
        DogeError::overflow(format!(
            "cannot / an Int and an Int: {}",
            past_largest_float("the result")
        ))
        .with_hint(QUOTIENT_HINT)
    })
}

/// `base ** exp` for a non-zero `base` and a negative `exp`: `1 / base ** -exp`,
/// rounded once. Its magnitude is at most 1, so it never overflows.
pub(super) fn int_negative_power(base: &Int, exp: &Int) -> f64 {
    let (base, exp) = (base.big(), exp.big());
    let count = exp.magnitude();
    let negative = base.is_negative() && count.bit(0);
    if let (Some(b), Some(n)) = (base.to_i64(), count.to_u32()) {
        if let Some(power) = b
            .checked_pow(n)
            .filter(|p| p.unsigned_abs() <= EXACT_FLOAT_INT.unsigned_abs())
        {
            return 1.0 / power as f64;
        }
    }
    let magnitude = match count.to_u32() {
        _ if base.magnitude().bits() == 1 => 1.0,
        Some(n)
            if u64::from(n).saturating_mul(base.bits().saturating_sub(1))
                < RECIPROCAL_ROUNDS_TO_ZERO_BITS =>
        {
            magnitude_quotient(&BigInt::from(1u8), &BigInt::from(base.magnitude().pow(n)))
                .unwrap_or(0.0)
        }
        _ => 0.0,
    };
    if negative {
        -magnitude
    } else {
        magnitude
    }
}

/// One Float division, when both operands are exactly Floats.
fn machine_quotient(a: i64, b: i64) -> Option<f64> {
    let exact = |n: i64| n.unsigned_abs() <= EXACT_FLOAT_INT.unsigned_abs();
    (exact(a) && exact(b)).then(|| a as f64 / b as f64)
}

/// The nearest Float to `x / y` (ties to even), or `None` past the largest one.
/// `y` must be non-zero.
fn exact_quotient(x: &BigInt, y: &BigInt) -> Option<f64> {
    if let Some(q) = x
        .to_i64()
        .zip(y.to_i64())
        .and_then(|(a, b)| machine_quotient(a, b))
    {
        return Some(q);
    }
    let negative = x.is_negative() != y.is_negative();
    let magnitude = magnitude_quotient(&x.abs(), &y.abs())?;
    Some(if negative { -magnitude } else { magnitude })
}

/// `x / y` for non-negative `x` and `y`.
fn magnitude_quotient(x: &BigInt, y: &BigInt) -> Option<f64> {
    if x.is_zero() {
        return Some(0.0);
    }
    let bits_apart = i64::try_from(x.bits())
        .ok()?
        .checked_sub(i64::try_from(y.bits()).ok()?)?;
    if bits_apart > MAX_EXP + 2 {
        return None;
    }
    if bits_apart < MIN_SUBNORMAL_EXP - 2 {
        return Some(0.0);
    }
    let shift = QUOTIENT_BITS.checked_sub(bits_apart)?;
    let (num, den) = if shift >= 0 {
        (x << shift.unsigned_abs(), y.clone())
    } else {
        (x.clone(), y << shift.unsigned_abs())
    };
    let quotient = num.checked_div(&den)?;
    let inexact = &quotient * &den != num;
    round_scaled(quotient.to_u64()?, inexact, shift)
}

/// Rounds `scaled * 2^-shift`, plus a nonzero fraction below it when `inexact`,
/// to the nearest Float. `scaled` has `QUOTIENT_BITS` or one more bits.
fn round_scaled(scaled: u64, inexact: bool, shift: i64) -> Option<f64> {
    let top_bit = i64::from(scaled.checked_ilog2()?);
    let exp = top_bit.checked_sub(shift)?;
    if exp > MAX_EXP {
        return None;
    }
    let kept = if exp >= MIN_NORMAL_EXP {
        SIGNIFICAND_BITS
    } else {
        exp.checked_sub(MIN_SUBNORMAL_EXP - 1)?
    };
    let dropped = u32::try_from(top_bit.checked_add(1)?.checked_sub(kept)?).ok()?;
    let unit = 1u64.checked_shl(dropped)?;
    let mut significand = scaled.checked_div(unit)?;
    let rest = scaled.checked_rem(unit)?;
    let half = unit >> 1;
    if rest > half || (rest == half && (inexact || significand & 1 == 1)) {
        significand = significand.checked_add(1)?;
    }
    // The significand's leading bit lands on the exponent field, so a carry out
    // of the significand bumps the exponent, up to infinity.
    let biased_exp = if exp >= MIN_NORMAL_EXP {
        u64::try_from(exp.checked_add(EXP_BIAS - 1)?).ok()?
    } else {
        0
    };
    let value = f64::from_bits((biased_exp << (SIGNIFICAND_BITS - 1)).checked_add(significand)?);
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::ops::{add, div, floordiv, mul, pow, rem, sub};

    fn quotient(x: impl Into<BigInt>, y: impl Into<BigInt>) -> Option<f64> {
        let (x, y) = (x.into(), y.into());
        magnitude_quotient(&x.abs(), &y.abs())
    }

    fn two_to(exp: u32) -> BigInt {
        BigInt::from(2).pow(exp)
    }

    /// Small enough that one Float division is the correctly rounded quotient,
    /// which the exact path must reproduce bit for bit.
    #[test]
    fn the_exact_path_matches_float_division_where_that_is_exact() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let x = next() >> (11 + next() % 50);
            let y = (next() >> (11 + next() % 50)).max(1);
            let expected = x as f64 / y as f64;
            assert_eq!(quotient(x, y), Some(expected), "{x} / {y}");
        }
    }

    /// Dividing by a power of two only scales, so the quotient is the Int's own
    /// correctly rounded Float, scaled.
    #[test]
    fn large_numerators_round_like_the_int_itself() {
        let mut x = BigInt::from(0x1234_5678_9ABC_DEF1u64);
        for k in 0..28u32 {
            x = &x * 0x9E37_79B9u64 + k;
            let scale = 3 * k;
            let expected = x.to_f64().map(|f| f / 2f64.powi(scale as i32));
            assert_eq!(
                quotient(x.clone(), two_to(scale)),
                expected,
                "{x} / 2^{scale}"
            );
        }
    }

    #[test]
    fn subnormal_quotients_round_to_nearest_even() {
        let smallest = f64::from_bits(1);
        assert_eq!(quotient(1, two_to(1074)), Some(smallest));
        assert_eq!(quotient(1, two_to(1075)), Some(0.0));
        assert_eq!(quotient(3, two_to(1076)), Some(smallest));
        assert_eq!(quotient(3, two_to(1075)), Some(2.0 * smallest));
        assert_eq!(quotient(1, two_to(1022)), Some(f64::MIN_POSITIVE));
        assert_eq!(quotient(1, two_to(1100)), Some(0.0));
    }

    #[test]
    fn quotients_at_the_top_of_the_float_range() {
        let max = (two_to(53) - 1) << 971;
        assert_eq!(quotient(max, 1), Some(f64::MAX));
        assert_eq!(quotient(two_to(1024) - 1, 1), None);
        assert_eq!(quotient(two_to(1024), 1), None);
        assert_eq!(quotient(two_to(1024), 2), Some(2f64.powi(1023)));
    }

    #[test]
    fn signs_follow_float_division() {
        let huge = BigInt::from(10).pow(400);
        assert_eq!(
            exact_quotient(&-huge.clone(), &(huge.clone() / 10)),
            Some(-10.0)
        );
        assert_eq!(
            exact_quotient(&BigInt::from(0), &-huge).map(f64::to_bits),
            Some((-0.0f64).to_bits())
        );
    }

    fn int(n: i64) -> Value {
        Value::int(n)
    }

    fn float(f: f64) -> Value {
        Value::Float(f)
    }

    fn ten_to(exp: u32) -> Value {
        Value::int(BigInt::from(10).pow(exp))
    }

    fn as_float(v: DogeResult) -> f64 {
        match v.unwrap() {
            Value::Float(f) => f,
            other => panic!("expected a Float, got {other:?}"),
        }
    }

    #[test]
    fn int_division_rounds_the_exact_quotient_once() {
        assert_eq!(as_float(div(&ten_to(400), &ten_to(399))), 10.0);
        assert_eq!(as_float(div(&int(1), &int(3))), 1.0 / 3.0);
        let big = Value::int(two_to(1100u32) + 1);
        assert_eq!(
            as_float(div(&big, &Value::int(two_to(1000)))),
            2f64.powi(100)
        );
        assert_eq!(as_float(div(&int(1), &ten_to(400))), 0.0);
        assert_eq!(
            as_float(div(&int(-1), &ten_to(400))).to_bits(),
            (-0.0f64).to_bits()
        );
        assert_eq!(
            as_float(div(&Value::int(two_to(1023)), &int(1))),
            2f64.powi(1023)
        );
    }

    #[test]
    fn an_int_quotient_past_the_largest_float_is_an_overflow() {
        let err = div(&ten_to(400), &int(3)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow);
        assert_eq!(
            err.message,
            "cannot / an Int and an Int: the result is past the largest Float (about 1.8e308)"
        );
        assert_eq!(err.hint(), Some(QUOTIENT_HINT));
        assert_eq!(
            div(&Value::int(two_to(1024)), &int(1)).unwrap_err().kind,
            ErrorKind::Overflow
        );
    }

    #[test]
    fn an_int_past_the_largest_float_never_mixes_into_float_math() {
        type Binary = fn(&Value, &Value) -> DogeResult;
        let ops: [(&str, Binary); 6] = [
            ("+", |a, b| add(a, b, &mut crate::NoHooks)),
            ("-", sub),
            ("*", mul),
            ("/", div),
            ("//", floordiv),
            ("%", rem),
        ];
        for (sym, op) in ops {
            let err = op(&ten_to(400), &float(0.5)).unwrap_err();
            assert_eq!(err.kind, ErrorKind::Overflow, "{sym}");
            assert_eq!(
                err.message,
                format!("cannot {sym} an Int and a Float: the Int is past the largest Float (about 1.8e308), so it cannot mix with a Float")
            );
            assert_eq!(err.hint(), Some(MIX_HINT), "{sym}");
            assert_eq!(
                op(&float(0.5), &ten_to(400)).unwrap_err().kind,
                ErrorKind::Overflow,
                "{sym}"
            );
        }
        for (base, exp) in [(ten_to(400), float(0.5)), (float(2.0), ten_to(400))] {
            let err = pow(&base, &exp).unwrap_err();
            assert_eq!(err.kind, ErrorKind::Overflow);
            assert!(err.message.ends_with("so it cannot mix with a Float"));
        }
        assert_eq!(
            as_float(add(&ten_to(300), &float(0.5), &mut crate::NoHooks)),
            1e300
        );
    }

    #[test]
    fn an_int_to_a_negative_int_power_rounds_the_exact_value_once() {
        assert_eq!(as_float(pow(&int(2), &int(-1))), 0.5);
        assert_eq!(as_float(pow(&int(-2), &int(-3))), -0.125);
        assert_eq!(as_float(pow(&int(10), &int(-2))), 0.01);
        assert_eq!(as_float(pow(&int(1), &int(-7))), 1.0);
        assert_eq!(as_float(pow(&int(-1), &int(-7))), -1.0);
        assert_eq!(
            as_float(pow(&Value::int(two_to(1024)), &int(-1))),
            f64::from_bits(1 << 50)
        );
        assert_eq!(as_float(pow(&ten_to(400), &int(-1))), 0.0);
        assert_eq!(as_float(pow(&int(10), &int(-400))), 0.0);
        let huge_negative = Value::int(-BigInt::from(10).pow(400));
        assert_eq!(as_float(pow(&int(2), &huge_negative.clone())), 0.0);
        assert_eq!(
            as_float(pow(&int(-2), &huge_negative)).to_bits(),
            0.0f64.to_bits()
        );
        assert_eq!(as_float(pow(&int(3), &int(-40))), 1.0 / 3f64.powi(40));
    }
}
