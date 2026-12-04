use std::cmp::Ordering;

use bigdecimal::{BigDecimal, RoundingMode, Signed, ToPrimitive, Zero};

use crate::args::{finite_float, float_to_int, needs};
use crate::display::brief;
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

/// An Int this long is shifted down before `log` reads it as a Float, so a
/// number past the largest Float still has a logarithm.
const LOG_SHIFT_BITS: u64 = 1000;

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
            Ok(Value::int(digits))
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

pub fn nerd_inf() -> Value {
    Value::Float(f64::INFINITY)
}

pub fn nerd_nan() -> Value {
    Value::Float(f64::NAN)
}

/// A Float function of one number. An input outside `domain` (where the function
/// has no real value) is a catchable `ValueError`, as for `sqrt`; NaN passes
/// through as NaN.
fn float_fn(
    fname: &str,
    x: &Value,
    domain: (fn(f64) -> bool, &str),
    f: fn(f64) -> f64,
) -> DogeResult {
    let v = numeric(fname, x)?;
    let (defined, wording) = domain;
    if !v.is_nan() && !defined(v) {
        return Err(outside_domain(fname, wording, x));
    }
    Ok(Value::Float(f(v)))
}

fn outside_domain(fname: &str, wording: &str, x: &Value) -> DogeError {
    DogeError::value_error(format!("nerd.{fname} needs {wording}, got {}", brief(x)))
}

const ANY: (fn(f64) -> bool, &str) = (|_| true, "a number");
const FINITE: (fn(f64) -> bool, &str) = (f64::is_finite, "a finite number");
const UNIT: (fn(f64) -> bool, &str) = (|v| (-1.0..=1.0).contains(&v), "a number from -1 to 1");
const POSITIVE: (fn(f64) -> bool, &str) = (|v| v > 0.0, "a number above 0");

pub fn nerd_exp(x: &Value) -> DogeResult {
    float_fn("exp", x, ANY, f64::exp)
}

pub fn nerd_sin(x: &Value) -> DogeResult {
    float_fn("sin", x, FINITE, f64::sin)
}

pub fn nerd_cos(x: &Value) -> DogeResult {
    float_fn("cos", x, FINITE, f64::cos)
}

pub fn nerd_tan(x: &Value) -> DogeResult {
    float_fn("tan", x, FINITE, f64::tan)
}

pub fn nerd_asin(x: &Value) -> DogeResult {
    float_fn("asin", x, UNIT, f64::asin)
}

pub fn nerd_acos(x: &Value) -> DogeResult {
    float_fn("acos", x, UNIT, f64::acos)
}

pub fn nerd_atan(x: &Value) -> DogeResult {
    float_fn("atan", x, ANY, f64::atan)
}

/// The angle of the point `(x, y)`, in `-pi..=pi`; defined everywhere.
pub fn nerd_atan2(y: &Value, x: &Value) -> DogeResult {
    let y = numeric("atan2", y)?;
    let x = numeric("atan2", x)?;
    Ok(Value::Float(y.atan2(x)))
}

/// Natural without `base`. Bases 2 and 10 use their exact routines, so a power
/// of the base comes out whole. `x` must be above 0 and `base` above 0 and not 1.
pub fn nerd_log(x: &Value, base: &Value) -> DogeResult {
    let ln = natural_log(x)?;
    let base_value = match base {
        Value::None => return Ok(Value::Float(ln)),
        _ => numeric("log", base)?,
    };
    if !base_value.is_nan() && (base_value <= 0.0 || base_value == 1.0) {
        return Err(outside_domain("log", "a base above 0 and not 1", base));
    }
    let direct = |f: fn(f64) -> f64| numeric("log", x).map(f);
    let result = match base_value {
        2.0 if fits_float(x) => direct(f64::log2)?,
        10.0 if fits_float(x) => direct(f64::log10)?,
        _ => ln / base_value.ln(),
    };
    Ok(Value::Float(result))
}

fn fits_float(x: &Value) -> bool {
    !matches!(x, Value::Int(n) if n.bits() > LOG_SHIFT_BITS)
}

/// `ln(x)`, reading an Int past the largest Float as `m * 2^k`.
fn natural_log(x: &Value) -> DogeResult<f64> {
    if let Value::Int(n) = x {
        if n.is_negative() || n.is_zero() {
            return Err(outside_domain("log", POSITIVE.1, x));
        }
        if let Some(shift) = n
            .bits()
            .checked_sub(LOG_SHIFT_BITS)
            .filter(|&shift| shift > 0)
        {
            let mantissa = (n.big().as_ref() >> shift)
                .to_f64()
                .unwrap_or(f64::INFINITY);
            return Ok(mantissa.ln() + shift as f64 * std::f64::consts::LN_2);
        }
    }
    let v = numeric("log", x)?;
    if !v.is_nan() && v <= 0.0 {
        return Err(outside_domain("log", POSITIVE.1, x));
    }
    Ok(v.ln())
}

/// An Int or Decimal is never NaN.
pub fn nerd_isnan(x: &Value) -> DogeResult {
    ensure_number("isnan", x)?;
    Ok(Value::Bool(matches!(x, Value::Float(f) if f.is_nan())))
}

/// An Int or Decimal is never infinite.
pub fn nerd_isinf(x: &Value) -> DogeResult {
    ensure_number("isinf", x)?;
    Ok(Value::Bool(matches!(x, Value::Float(f) if f.is_infinite())))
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

/// Half away from zero. Without `digits` the result is an Int; with them it
/// keeps `x`'s type, rounded to that many places after the point (before it,
/// when negative). A Float rounds its shortest decimal form, the one `bark`
/// shows, so `nerd.round(2.675, 2)` is `2.68`.
pub fn nerd_round(x: &Value, digits: &Value) -> DogeResult {
    ensure_number("round", x)?;
    let digits = match digits {
        Value::None => return round_like("round", x, f64::round, RoundingMode::HalfUp),
        Value::Int(n) => n
            .to_i64()
            .unwrap_or(if n.is_negative() { i64::MIN } else { i64::MAX }),
        other => return Err(needs("nerd.round", "an Int for digits", other)),
    };
    match x {
        Value::Int(n) if digits >= 0 => Ok(Value::Int(n.clone())),
        Value::Int(n) => {
            let (rounded, _) = round_places(&n.to_decimal(), digits).into_bigint_and_exponent();
            Ok(Value::int(rounded))
        }
        Value::Float(f) if !f.is_finite() => Ok(x.clone()),
        Value::Float(f) => {
            let shortest: BigDecimal = format!("{f}")
                .parse()
                .map_err(|_| DogeError::value_error(format!("nerd.round cannot read {f}")))?;
            let rounded = round_places(&shortest, digits).to_f64().unwrap_or(*f);
            Ok(Value::Float(if rounded == 0.0 {
                rounded.copysign(*f)
            } else {
                rounded
            }))
        }
        Value::Decimal(d) => Ok(Value::decimal(round_places(d, digits))),
        _ => Err(needs("nerd.round", "a number", x)),
    }
}

/// `d` rounded half away from zero to `digits` places after the point, never
/// written with an exponent. Places it already lacks are not added, and a
/// rounding far left of its first digit is zero without dividing at all.
fn round_places(d: &BigDecimal, digits: i64) -> BigDecimal {
    let (unscaled, scale) = d.as_bigint_and_exponent();
    if digits >= scale {
        return d.clone();
    }
    let most_digits = (unscaled.bits().saturating_mul(302) / 1000).saturating_add(1);
    let whole_digits = i64::try_from(most_digits)
        .unwrap_or(i64::MAX)
        .saturating_sub(scale);
    if digits < whole_digits.saturating_neg() {
        return BigDecimal::zero();
    }
    let rounded = d.with_scale_round(digits, RoundingMode::HalfUp);
    if digits < 0 {
        rounded.with_scale(0)
    } else {
        rounded
    }
}

/// Keeps the winner's type; a tie returns `a`, except that -0.0 is below 0.
/// Compares like `<`. A NaN on either side is the result. Both as IEEE 754-2019
/// `minimum` gives.
pub fn nerd_min(a: &Value, b: &Value) -> DogeResult {
    ensure_number("min", a)?;
    ensure_number("min", b)?;
    Ok(match crate::ops::order(a, b)? {
        Some(Ordering::Greater) => b.clone(),
        Some(Ordering::Equal) if is_negative_zero(b) && !is_negative_zero(a) => b.clone(),
        Some(_) => a.clone(),
        None => the_nan(a, b),
    })
}

/// Keeps the winner's type; a tie returns `a`, except that 0 is above -0.0. A
/// NaN on either side is the result. Both as IEEE 754-2019 `maximum` gives.
pub fn nerd_max(a: &Value, b: &Value) -> DogeResult {
    ensure_number("max", a)?;
    ensure_number("max", b)?;
    Ok(match crate::ops::order(a, b)? {
        Some(Ordering::Less) => b.clone(),
        Some(Ordering::Equal) if is_negative_zero(a) && !is_negative_zero(b) => b.clone(),
        Some(_) => a.clone(),
        None => the_nan(a, b),
    })
}

fn is_negative_zero(v: &Value) -> bool {
    matches!(v, Value::Float(f) if *f == 0.0 && f.is_sign_negative())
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
    crate::ops::pow(a, b)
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
        let expected = Value::int(-BigInt::from(i64::MIN));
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
            &nerd_round(&Value::Float(2.5), &Value::None).unwrap(),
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
            &nerd_round(&dec("2.5"), &Value::None).unwrap(),
            &Value::int(3)
        ));
    }

    #[test]
    fn round_to_digits_keeps_the_type() {
        let round = |x: Value, digits: i64| nerd_round(&x, &Value::int(digits)).unwrap();
        let shown = |v: Value| format!("{} {}", v.type_name(), v);
        assert_eq!(shown(round(Value::Float(2.675), 2)), "Float 2.68");
        assert_eq!(shown(round(Value::Float(-2.5), 0)), "Float -3.0");
        assert_eq!(shown(round(Value::Float(1234.5), -2)), "Float 1200.0");
        assert_eq!(shown(round(Value::Float(-0.001), 2)), "Float -0.0");
        assert_eq!(shown(round(Value::Float(0.1), 5)), "Float 0.1");
        assert_eq!(shown(round(dec("2.675"), 2)), "Decimal 2.68");
        assert_eq!(shown(round(dec("1.20"), 5)), "Decimal 1.20");
        assert_eq!(shown(round(dec("1250"), -2)), "Decimal 1300");
        assert_eq!(shown(round(Value::int(1234), -2)), "Int 1200");
        assert_eq!(shown(round(Value::int(-1250), -2)), "Int -1300");
        assert_eq!(shown(round(Value::int(1234), 2)), "Int 1234");
        assert_eq!(shown(round(Value::int(1234), i64::MIN)), "Int 0");
        assert_eq!(shown(round(Value::Float(f64::INFINITY), 2)), "Float inf");
        let err = nerd_round(&Value::Float(1.5), &Value::Float(1.0)).unwrap_err();
        assert_eq!(
            err.message,
            "nerd.round needs an Int for digits, got a Float"
        );
    }

    #[test]
    fn rounding_nan_is_a_value_error_and_infinity_an_overflow() {
        for (name, op) in [
            ("floor", nerd_floor as fn(&Value) -> DogeResult),
            ("ceil", nerd_ceil),
            ("round", |x| nerd_round(x, &Value::None)),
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
    fn min_max_order_negative_zero_below_zero() {
        let neg = Value::Float(-0.0);
        let pos = Value::Float(0.0);
        let sign = |v: Value| match v {
            Value::Float(f) => f.is_sign_negative(),
            other => panic!("expected a Float, got {other:?}"),
        };
        assert!(sign(nerd_min(&neg, &pos).unwrap()));
        assert!(sign(nerd_min(&pos, &neg).unwrap()));
        assert!(!sign(nerd_max(&neg, &pos).unwrap()));
        assert!(!sign(nerd_max(&pos, &neg).unwrap()));
        assert!(sign(nerd_min(&Value::int(0), &neg).unwrap()));
        assert!(matches!(
            nerd_max(&neg, &Value::int(0)).unwrap(),
            Value::Int(_)
        ));
        assert!(matches!(
            nerd_min(&Value::int(0), &pos).unwrap(),
            Value::Int(_)
        ));
    }

    fn float(v: DogeResult) -> f64 {
        match v.unwrap() {
            Value::Float(f) => f,
            other => panic!("expected a Float, got {other:?}"),
        }
    }

    #[test]
    fn log_is_natural_or_in_a_base_and_exact_for_powers_of_2_and_10() {
        assert_eq!(
            float(nerd_log(&Value::Float(std::f64::consts::E), &Value::None)),
            1.0
        );
        assert_eq!(float(nerd_log(&Value::int(1000), &Value::int(10))), 3.0);
        assert_eq!(float(nerd_log(&Value::int(1024), &Value::int(2))), 10.0);
        assert!((float(nerd_log(&Value::int(81), &Value::int(3))) - 4.0).abs() < 1e-12);
        let huge = Value::int(BigInt::from(10).pow(400));
        assert!((float(nerd_log(&huge, &Value::int(10))) - 400.0).abs() < 1e-9);
        assert!((float(nerd_log(&huge, &Value::None)) - 400.0 * 10f64.ln()).abs() < 1e-9);
        assert!(float(nerd_log(&Value::Float(f64::NAN), &Value::None)).is_nan());
        assert_eq!(
            float(nerd_log(&Value::Float(f64::INFINITY), &Value::None)),
            f64::INFINITY
        );
    }

    #[test]
    fn log_outside_its_domain_is_a_value_error() {
        let err = nerd_log(&Value::int(0), &Value::None).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(err.message, "nerd.log needs a number above 0, got 0");
        assert_eq!(
            nerd_log(&Value::Float(-2.5), &Value::None)
                .unwrap_err()
                .message,
            "nerd.log needs a number above 0, got -2.5"
        );
        assert_eq!(
            nerd_log(&Value::int(8), &Value::int(1))
                .unwrap_err()
                .message,
            "nerd.log needs a base above 0 and not 1, got 1"
        );
        assert_eq!(
            nerd_log(&Value::int(8), &Value::int(-2)).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn trig_and_exp_follow_ieee_with_domain_errors_catchable() {
        assert_eq!(float(nerd_exp(&Value::int(0))), 1.0);
        assert_eq!(float(nerd_exp(&Value::int(1000))), f64::INFINITY);
        assert_eq!(float(nerd_sin(&Value::int(0))), 0.0);
        assert_eq!(float(nerd_cos(&Value::int(0))), 1.0);
        assert_eq!(
            float(nerd_atan2(&Value::int(1), &Value::int(0))),
            std::f64::consts::FRAC_PI_2
        );
        assert_eq!(
            float(nerd_atan(&Value::Float(f64::INFINITY))),
            std::f64::consts::FRAC_PI_2
        );
        assert_eq!(
            float(nerd_asin(&Value::int(1))),
            std::f64::consts::FRAC_PI_2
        );
        assert!(float(nerd_cos(&Value::Float(f64::NAN))).is_nan());
        assert_eq!(
            nerd_sin(&Value::Float(f64::INFINITY)).unwrap_err().message,
            "nerd.sin needs a finite number, got inf"
        );
        assert_eq!(
            nerd_acos(&Value::int(2)).unwrap_err().message,
            "nerd.acos needs a number from -1 to 1, got 2"
        );
        assert_eq!(
            nerd_tan(&Value::str("x")).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn isnan_and_isinf_answer_for_every_number() {
        let yes = |v: DogeResult| matches!(v.unwrap(), Value::Bool(true));
        assert!(yes(nerd_isnan(&nerd_nan())));
        assert!(!yes(nerd_isnan(&Value::int(1))));
        assert!(yes(nerd_isinf(&nerd_inf())));
        assert!(yes(nerd_isinf(&Value::Float(f64::NEG_INFINITY))));
        assert!(!yes(nerd_isinf(&dec("1.5"))));
        assert_eq!(
            nerd_isnan(&Value::None).unwrap_err().kind,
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
        let expected = Value::int(BigInt::from(10).pow(100u32));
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
