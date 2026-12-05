//! Int, Float, and Decimal laws: arithmetic against a BigInt model, the
//! floor-division identity, exact Int/Float comparison, and conversions that
//! round-trip.

mod props;

use doge_runtime::{
    floordiv, lt, mul, pow, rem, shl, shr, sub, to_float, to_int, DogeResult, ErrorKind, NoHooks,
    Value,
};
use num_bigint::BigInt;
use props::{big, binop, dec, eq, int, show, to_str, truthy};
use proptest::prelude::*;

/// `+` with no program running: no class has a hook.
fn add(a: &Value, b: &Value) -> DogeResult {
    doge_runtime::add(a, b, &mut NoHooks)
}

fn digits() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<i64>().prop_map(|n| n.to_string()),
        "-?[1-9][0-9]{0,60}",
        Just("0".to_string()),
    ]
}

fn model(digits: &str) -> BigInt {
    digits.parse().expect("the strategy yields integer digits")
}

/// Floor division as SYNTAX.md defines it: the quotient rounds toward negative
/// infinity, so the remainder takes the divisor's sign.
fn model_floordiv(a: &BigInt, b: &BigInt) -> (BigInt, BigInt) {
    let (q, r) = (a / b, a % b);
    let zero = BigInt::from(0);
    if r != zero && ((r < zero) != (*b < zero)) {
        (q - 1, r + b)
    } else {
        (q, r)
    }
}

/// The exact value of a finite Float as `mantissa * 2^exponent`.
fn float_parts(f: f64) -> (BigInt, i32) {
    let bits = f.to_bits();
    let sign = if bits >> 63 == 0 { 1 } else { -1 };
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & 0x000f_ffff_ffff_ffff;
    let (mantissa, exponent) = if exponent == 0 {
        (fraction, -1074)
    } else {
        (fraction | 0x0010_0000_0000_0000, exponent - 1075)
    };
    (BigInt::from(mantissa) * sign, exponent)
}

/// Compares an Int with a finite Float exactly, with no rounding of either side.
fn exact_cmp(n: &BigInt, f: f64) -> std::cmp::Ordering {
    let (mantissa, exponent) = float_parts(f);
    if exponent >= 0 {
        n.cmp(&(mantissa << exponent as usize))
    } else {
        (n << (-exponent) as usize).cmp(&mantissa)
    }
}

fn finite_float() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<f64>().prop_filter("finite", |f| f.is_finite()),
        (-1e6_f64..1e6).prop_map(f64::trunc),
        Just(9_007_199_254_740_992.0),
        Just(9_007_199_254_740_993.0),
        Just(-0.0),
        Just(f64::MAX),
        Just(f64::MIN_POSITIVE),
        Just(5e-324),
    ]
}

fn decimal_text() -> impl Strategy<Value = String> {
    decimal_with("-?[0-9]{1,40}", "[0-9]{1,40}")
}

fn decimal_with(whole: &'static str, fraction: &'static str) -> impl Strategy<Value = String> {
    (whole, proptest::option::of(fraction)).prop_map(|(whole, fraction)| match fraction {
        Some(fraction) => format!("{whole}.{fraction}"),
        None => whole,
    })
}

/// `(unscaled, scale)`, zeros and ones among them at every scale, where a
/// decimal library is most tempted to take a shortcut.
fn scaled_decimal() -> impl Strategy<Value = (BigInt, i64)> {
    let unscaled = prop_oneof![
        Just("0".to_string()),
        Just("1".to_string()),
        Just("-1".to_string()),
        "-?[1-9][0-9]{0,30}",
    ];
    (unscaled, -10_i64..30).prop_map(|(digits, scale)| (model(&digits), scale))
}

/// `dec` of `unscaled × 10^-scale`, written so that its scale is `scale`.
fn dec_of((unscaled, scale): &(BigInt, i64)) -> Value {
    dec(&format!("{unscaled}e{}", -scale))
}

fn parts(value: &Value) -> Option<(BigInt, i64)> {
    match value {
        Value::Decimal(d) => Some((d.unscaled().clone(), d.scale())),
        _ => None,
    }
}

/// Both at the larger scale, as SYNTAX.md §3 aligns `+`, `-` and `%`.
fn aligned(x: &(BigInt, i64), y: &(BigInt, i64)) -> (BigInt, BigInt, i64) {
    let scale = x.1.max(y.1);
    let widen = |(n, own): &(BigInt, i64)| n * BigInt::from(10).pow((scale - own) as u32);
    (widen(x), widen(y), scale)
}

fn nonzero_digits() -> impl Strategy<Value = String> {
    digits().prop_filter("a nonzero divisor", |digits| {
        model(digits) != BigInt::from(0)
    })
}

fn check_decimal_floor_division(a: &str, b: &str) -> Result<(), TestCaseError> {
    let (va, vb) = (dec(a), dec(b));
    if truthy(binop(eq, &vb, &int(0))) {
        return Ok(());
    }
    let q = binop(floordiv, &va, &vb).expect("Decimal // nonzero Decimal");
    let r = binop(rem, &va, &vb).expect("Decimal % nonzero Decimal");
    let whole = binop(floordiv, &q, &int(1)).expect("q // 1");
    prop_assert!(
        truthy(binop(eq, &q, &whole)),
        "{} // {} = {} is not whole",
        a,
        b,
        show(&q)
    );
    let back = binop(add, &binop(mul, &q, &vb).expect("q * b"), &r).expect("+ r");
    prop_assert!(
        truthy(binop(eq, &back, &va)),
        "{} != ({} // {}) * {} + {} % {}: q = {}, r = {}",
        a,
        a,
        b,
        b,
        a,
        b,
        show(&q),
        show(&r)
    );
    let zero = int(0);
    let r_negative = truthy(binop(lt, &r, &zero));
    let b_negative = truthy(binop(lt, &vb, &zero));
    prop_assert!(
        truthy(binop(eq, &r, &zero)) || r_negative == b_negative,
        "{} % {} = {} does not take the divisor's sign",
        a,
        b,
        show(&r)
    );
    Ok(())
}

proptest! {
    #![proptest_config(props::config())]

    #[test]
    fn int_arithmetic_matches_the_bigint_model(a in digits(), b in digits()) {
        let (x, y) = (model(&a), model(&b));
        let (va, vb) = (big(&a), big(&b));
        prop_assert_eq!(show(&binop(add, &va, &vb).expect("Int + Int")), (&x + &y).to_string());
        prop_assert_eq!(show(&binop(sub, &va, &vb).expect("Int - Int")), (&x - &y).to_string());
        prop_assert_eq!(show(&binop(mul, &va, &vb).expect("Int * Int")), (&x * &y).to_string());
        if y == BigInt::from(0) {
            let err = binop(floordiv, &va, &vb).expect_err("// by zero");
            prop_assert_eq!(err.kind, ErrorKind::DivisionByZero);
            let err = binop(rem, &va, &vb).expect_err("% by zero");
            prop_assert_eq!(err.kind, ErrorKind::DivisionByZero);
        } else {
            let (q, r) = model_floordiv(&x, &y);
            prop_assert_eq!(show(&binop(floordiv, &va, &vb).expect("Int // Int")), q.to_string());
            prop_assert_eq!(show(&binop(rem, &va, &vb).expect("Int % Int")), r.to_string());
        }
    }

    #[test]
    fn int_floor_division_identity(a in digits(), b in nonzero_digits()) {
        let (va, vb) = (big(&a), big(&b));
        let q = binop(floordiv, &va, &vb).expect("Int // nonzero Int");
        let r = binop(rem, &va, &vb).expect("Int % nonzero Int");
        let back = binop(add, &binop(mul, &q, &vb).expect("q * b"), &r).expect("+ r");
        prop_assert!(truthy(binop(eq, &back, &va)), "{} != ({} // {}) * {} + {} % {}", a, a, b, b, a, b);
    }

    #[test]
    fn decimal_floor_division_identity(a in decimal_text(), b in decimal_text()) {
        check_decimal_floor_division(&a, &b)?;
    }

    #[test]
    fn decimal_floor_division_identity_past_100_digits(
        a in decimal_with("-?[0-9]{90,130}", "[0-9]{1,20}"),
        b in decimal_text(),
    ) {
        check_decimal_floor_division(&a, &b)?;
    }

    #[test]
    fn shifts_are_multiplication_and_floor_division_by_powers_of_two(a in digits(), k in 0_u32..200) {
        let va = big(&a);
        let power = BigInt::from(1) << k as usize;
        let x = model(&a);
        prop_assert_eq!(show(&binop(shl, &va, &int(i64::from(k))).expect("<<")), (&x * &power).to_string());
        prop_assert_eq!(show(&binop(shr, &va, &int(i64::from(k))).expect(">>")), model_floordiv(&x, &power).0.to_string());
    }

    #[test]
    fn int_float_comparison_is_exact(a in digits(), f in finite_float()) {
        let n = model(&a);
        let (vi, vf) = (big(&a), Value::Float(f));
        let ordering = exact_cmp(&n, f);
        prop_assert_eq!(truthy(binop(eq, &vi, &vf)), ordering.is_eq(), "{} == {:e}", a, f);
        prop_assert_eq!(truthy(binop(lt, &vi, &vf)), ordering.is_lt(), "{} < {:e}", a, f);
        prop_assert_eq!(truthy(binop(lt, &vf, &vi)), ordering.is_gt(), "{:e} < {}", f, a);
    }

    #[test]
    fn a_float_near_an_int_compares_exactly(n in any::<i64>()) {
        let f = n as f64;
        let ordering = exact_cmp(&BigInt::from(n), f);
        prop_assert_eq!(truthy(binop(eq, &int(n), &Value::Float(f))), ordering.is_eq(), "{} == {:e}", n, f);
        prop_assert_eq!(truthy(binop(lt, &int(n), &Value::Float(f))), ordering.is_lt(), "{} < {:e}", n, f);
    }

    #[test]
    fn float_display_reads_back_exactly(f in any::<f64>()) {
        let text = to_str(&Value::Float(f));
        let back = to_float(&text).expect("a printed Float reads back");
        let Value::Float(g) = back else {
            return Err(TestCaseError::fail(format!("float({}) is not a Float", show(&text))));
        };
        if f.is_nan() {
            prop_assert!(g.is_nan(), "{} reads back as {}", show(&text), g);
        } else {
            prop_assert_eq!(f.to_bits(), g.to_bits(), "{} reads back as {:e}", show(&text), g);
        }
    }

    #[test]
    fn int_display_reads_back(a in digits()) {
        let value = big(&a);
        let back = to_int(&to_str(&value), &Value::None).expect("a printed Int reads back");
        prop_assert!(truthy(binop(eq, &back, &value)));
        prop_assert_eq!(show(&value), model(&a).to_string());
    }

    #[test]
    fn int_of_a_float_truncates_toward_zero(f in finite_float()) {
        let (mantissa, exponent) = float_parts(f.trunc());
        let expected = if exponent >= 0 {
            mantissa << exponent as usize
        } else {
            mantissa >> (-exponent) as usize
        };
        let got = to_int(&Value::Float(f), &Value::None).expect("a finite Float becomes an Int");
        prop_assert_eq!(show(&got), expected.to_string());
    }

    #[test]
    fn decimal_results_take_the_scale_the_rule_gives(
        x in scaled_decimal(),
        y in scaled_decimal(),
        k in 0_u32..5,
        n in -3_i64..4,
    ) {
        let (vx, vy) = (dec_of(&x), dec_of(&y));
        let (a, b, scale) = aligned(&x, &y);
        prop_assert_eq!(parts(&add(&vx, &vy).expect("+")), Some((&a + &b, scale)));
        prop_assert_eq!(parts(&binop(sub, &vx, &vy).expect("-")), Some((&a - &b, scale)));
        let product = (&x.0 * &y.0, x.1 + y.1);
        prop_assert_eq!(parts(&binop(mul, &vx, &vy).expect("*")), Some(product));
        if b != BigInt::from(0) {
            let remainder = model_floordiv(&a, &b).1;
            prop_assert_eq!(parts(&binop(rem, &vx, &vy).expect("%")), Some((remainder, scale)));
        }
        let power = (x.0.pow(k), x.1 * i64::from(k));
        prop_assert_eq!(parts(&binop(pow, &vx, &int(i64::from(k))).expect("**")), Some(power));
        let with_int = aligned(&x, &(BigInt::from(n), 0));
        let sum = (&with_int.0 + &with_int.1, with_int.2);
        prop_assert_eq!(parts(&add(&vx, &int(n)).expect("+ Int")), Some(sum));
        let scaled = (&x.0 * n, x.1);
        prop_assert_eq!(parts(&binop(mul, &int(n), &vx).expect("Int *")), Some(scaled));
    }

    #[test]
    fn decimal_display_reads_back(text in decimal_text()) {
        let value = dec(&text);
        let back = doge_runtime::to_decimal(&to_str(&value)).expect("a printed Decimal reads back");
        prop_assert!(truthy(binop(eq, &back, &value)), "{} shows as {}", text, show(&value));
    }
}
