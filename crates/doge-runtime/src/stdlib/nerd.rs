use std::cmp::Ordering;

use bigdecimal::{RoundingMode, Signed, ToPrimitive};

use crate::args::{finite_float, float_to_int, needs};
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

/// For the always-Float helpers (`sqrt`); exactness is lost on purpose.
fn numeric(fname: &str, v: &Value) -> DogeResult<f64> {
    match v {
        Value::Int(n) => finite_float(format_args!("nerd.{fname}"), v, n.to_f64()),
        Value::Float(f) => Ok(*f),
        Value::Decimal(d) => finite_float(format_args!("nerd.{fname}"), v, d.to_f64()),
        _ => Err(needs(format_args!("nerd.{fname}"), "a number", v)),
    }
}

fn ensure_number(fname: &str, v: &Value) -> DogeResult<()> {
    if matches!(v, Value::Int(_) | Value::Float(_) | Value::Decimal(_)) {
        Ok(())
    } else {
        Err(needs(format_args!("nerd.{fname}"), "a number", v))
    }
}

/// A Decimal rounds exactly with `mode`; a Float goes through `float_op`.
fn round_like(
    fname: &str,
    x: &Value,
    float_op: impl Fn(f64) -> f64,
    mode: RoundingMode,
) -> DogeResult {
    match x {
        Value::Int(n) => Ok(Value::Int(n.clone())),
        Value::Float(f) => {
            float_to_int(Some(&format_args!("nerd.{fname}")), float_op(*f)).map(Value::Int)
        }
        Value::Decimal(d) => {
            let (digits, _) = d.with_scale_round(0, mode).into_bigint_and_exponent();
            Ok(Value::Int(digits))
        }
        _ => Err(needs(format_args!("nerd.{fname}"), "a number", x)),
    }
}

pub fn nerd_pi() -> Value {
    Value::Float(std::f64::consts::PI)
}

pub fn nerd_e() -> Value {
    Value::Float(std::f64::consts::E)
}

/// Keeps the argument's type.
pub fn nerd_abs(x: &Value) -> DogeResult {
    match x {
        Value::Int(n) => Ok(Value::Int(n.abs())),
        Value::Float(f) => Ok(Value::Float(f.abs())),
        Value::Decimal(d) => Ok(Value::decimal(d.abs())),
        _ => Err(needs("nerd.abs", "a number", x)),
    }
}

/// Always a Float. A negative input is a catchable `ValueError`.
pub fn nerd_sqrt(x: &Value) -> DogeResult {
    let f = numeric("sqrt", x)?;
    if f < 0.0 {
        return Err(DogeError::value_error("cannot sqrt a negative number"));
    }
    Ok(Value::Float(f.sqrt()))
}

pub fn nerd_floor(x: &Value) -> DogeResult {
    round_like("floor", x, f64::floor, RoundingMode::Floor)
}

pub fn nerd_ceil(x: &Value) -> DogeResult {
    round_like("ceil", x, f64::ceil, RoundingMode::Ceiling)
}

/// Half away from zero.
pub fn nerd_round(x: &Value) -> DogeResult {
    round_like("round", x, f64::round, RoundingMode::HalfUp)
}

/// Keeps the winner's type; a tie returns `a`. Compares like `<`. A NaN on
/// either side is the result, as IEEE 754-2019 `minimum` gives.
pub fn nerd_min(a: &Value, b: &Value) -> DogeResult {
    ensure_number("min", a)?;
    ensure_number("min", b)?;
    Ok(match crate::ops::order(a, b)? {
        Some(Ordering::Greater) => b.clone(),
        Some(_) => a.clone(),
        None => the_nan(a, b),
    })
}

/// Keeps the winner's type; a tie returns `a`. A NaN on either side is the
/// result, as IEEE 754-2019 `maximum` gives.
pub fn nerd_max(a: &Value, b: &Value) -> DogeResult {
    ensure_number("max", a)?;
    ensure_number("max", b)?;
    Ok(match crate::ops::order(a, b)? {
        Some(Ordering::Less) => b.clone(),
        Some(_) => a.clone(),
        None => the_nan(a, b),
    })
}

/// For two unordered numbers: whichever is the NaN, `a` when both are.
fn the_nan(a: &Value, b: &Value) -> Value {
    if crate::ops::is_nan(a) {
        a.clone()
    } else {
        b.clone()
    }
}

/// Exactly the `**` operator.
pub fn nerd_pow(a: &Value, b: &Value) -> DogeResult {
    crate::ops::pow(a.clone(), b.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::ops::values_equal;
    use num_bigint::BigInt;

    fn dec(s: &str) -> Value {
        Value::decimal(s.parse().unwrap())
    }

    #[test]
    fn abs_keeps_type_and_never_overflows() {
        assert!(values_equal(
            &nerd_abs(&Value::int(-5)).unwrap(),
            &Value::int(5)
        ));
        assert!(matches!(nerd_abs(&Value::Float(-2.5)).unwrap(), Value::Float(f) if f == 2.5));
        assert!(values_equal(&nerd_abs(&dec("-2.5")).unwrap(), &dec("2.5")));
        let expected = Value::Int(-BigInt::from(i64::MIN));
        assert!(values_equal(
            &nerd_abs(&Value::int(i64::MIN)).unwrap(),
            &expected
        ));
        assert_eq!(
            nerd_abs(&Value::str("x")).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn sqrt_is_float_and_rejects_negatives() {
        assert!(matches!(nerd_sqrt(&Value::int(16)).unwrap(), Value::Float(f) if f == 4.0));
        assert_eq!(
            nerd_sqrt(&Value::int(-1)).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn sqrt_keeps_its_domain_at_the_ieee_extremes() {
        let sqrt_of = |f: f64| match nerd_sqrt(&Value::Float(f)).unwrap() {
            Value::Float(r) => r,
            other => panic!("expected a Float, got {other:?}"),
        };
        assert_eq!(sqrt_of(f64::INFINITY), f64::INFINITY);
        assert!(sqrt_of(f64::NAN).is_nan());
        assert_eq!(sqrt_of(-0.0).to_bits(), (-0.0f64).to_bits());
        assert_eq!(
            nerd_sqrt(&Value::Float(f64::NEG_INFINITY))
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn floor_ceil_round_yield_ints() {
        assert!(values_equal(
            &nerd_floor(&Value::Float(2.9)).unwrap(),
            &Value::int(2)
        ));
        assert!(values_equal(
            &nerd_ceil(&Value::Float(2.1)).unwrap(),
            &Value::int(3)
        ));
        assert!(values_equal(
            &nerd_round(&Value::Float(2.5)).unwrap(),
            &Value::int(3)
        ));
        assert!(values_equal(
            &nerd_floor(&Value::int(7)).unwrap(),
            &Value::int(7)
        ));
        assert!(values_equal(
            &nerd_floor(&dec("2.9")).unwrap(),
            &Value::int(2)
        ));
        assert!(values_equal(
            &nerd_ceil(&dec("-2.9")).unwrap(),
            &Value::int(-2)
        ));
        assert!(values_equal(
            &nerd_round(&dec("2.5")).unwrap(),
            &Value::int(3)
        ));
    }

    #[test]
    fn rounding_nan_is_a_value_error_and_infinity_an_overflow() {
        for (name, op) in [
            ("floor", nerd_floor as fn(&Value) -> DogeResult),
            ("ceil", nerd_ceil),
            ("round", nerd_round),
        ] {
            let err = op(&Value::Float(f64::NAN)).unwrap_err();
            assert_eq!(err.kind, ErrorKind::ValueError);
            assert_eq!(
                err.message,
                format!("nerd.{name} cannot turn NaN into an Int")
            );
            let err = op(&Value::Float(f64::INFINITY)).unwrap_err();
            assert_eq!(err.kind, ErrorKind::Overflow);
            assert_eq!(
                err.message,
                format!("nerd.{name} cannot turn inf into an Int: an Int is always finite")
            );
        }
    }

    #[test]
    fn min_max_keep_the_winners_type() {
        assert!(
            matches!(nerd_min(&Value::int(3), &Value::Float(2.5)).unwrap(), Value::Float(f) if f == 2.5)
        );
        assert!(values_equal(
            &nerd_max(&Value::int(3), &Value::Float(2.5)).unwrap(),
            &Value::int(3)
        ));
        assert!(values_equal(
            &nerd_min(&Value::int(3), &dec("1.5")).unwrap(),
            &dec("1.5")
        ));
        assert!(values_equal(
            &nerd_min(&Value::int(4), &Value::Float(4.0)).unwrap(),
            &Value::int(4)
        ));
        assert_eq!(
            nerd_min(&Value::str("a"), &Value::str("b"))
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn min_max_of_a_nan_are_nan() {
        let is_nan = |v: Value| matches!(v, Value::Float(f) if f.is_nan());
        let nan = Value::Float(f64::NAN);
        for other in [
            Value::int(3),
            Value::Float(2.5),
            Value::Float(f64::NEG_INFINITY),
            dec("1.5"),
            nan.clone(),
        ] {
            assert!(is_nan(nerd_min(&nan, &other).unwrap()));
            assert!(is_nan(nerd_min(&other, &nan).unwrap()));
            assert!(is_nan(nerd_max(&nan, &other).unwrap()));
            assert!(is_nan(nerd_max(&other, &nan).unwrap()));
        }
    }

    #[test]
    fn pow_is_int_for_int_base_and_grows_past_i64() {
        assert!(values_equal(
            &nerd_pow(&Value::int(2), &Value::int(10)).unwrap(),
            &Value::int(1024)
        ));
        assert!(matches!(
            nerd_pow(&Value::int(2), &Value::Float(0.5)).unwrap(),
            Value::Float(_)
        ));
        let expected = Value::Int(BigInt::from(10).pow(100u32));
        assert!(values_equal(
            &nerd_pow(&Value::int(10), &Value::int(100)).unwrap(),
            &expected
        ));
    }

    #[test]
    fn a_number_past_the_largest_float_is_an_overflow_not_infinity() {
        let huge = Value::int(BigInt::from(10).pow(400));
        let err = nerd_sqrt(&huge).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow);
        assert_eq!(
            err.message,
            "nerd.sqrt needs a number a Float can hold, but this Int is past the largest Float (about 1.8e308)"
        );
        assert_eq!(
            nerd_sqrt(&dec("1e400")).unwrap_err().kind,
            ErrorKind::Overflow
        );
        let big = Value::int(BigInt::from(2).pow(1000));
        assert!(matches!(nerd_sqrt(&big).unwrap(), Value::Float(f) if f == 2f64.powi(500)));
    }
}
