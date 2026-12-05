use std::rc::Rc;

use bigdecimal::{BigDecimal, ToPrimitive};

use super::decimal::{decimal_divmod, decimal_pow, decimal_product, decimal_quotient, decimal_sum};
use super::float::{float_operands, int_negative_power, int_quotient};
use super::int::{int_add, int_divmod, int_mul, int_neg, int_pow, int_sub};
use super::{as_decimal, is_decimal, is_float, is_numeric};
use crate::display::{brief_int, display};
use crate::error::{DogeError, DogeResult};
use crate::functions::Engine;
use crate::hooks::NoHooks;
use crate::value::{Int, Value};

fn type_err_binop(sym: &str, a: &Value, b: &Value) -> DogeError {
    DogeError::type_error(format!(
        "cannot {sym} {} and {}",
        a.describe(),
        b.describe()
    ))
}

pub(super) fn div_by_zero(sym: &str) -> DogeError {
    DogeError::division_by_zero(format!("cannot {sym} by zero"))
}

fn repetition_overflow(count: &Int) -> DogeError {
    DogeError::overflow(format!(
        "repeat count {} produces a sequence that is too large",
        brief_int(count)
    ))
}

/// A user-sized allocation must never abort the process, so allocator failure
/// is a catchable `Overflow`.
pub(crate) fn try_vec_with_capacity<T>(
    len: usize,
    too_large: impl FnOnce() -> String,
) -> DogeResult<Vec<T>> {
    let mut items = Vec::new();
    items
        .try_reserve_exact(len)
        .map_err(|_| DogeError::overflow(too_large()))?;
    Ok(items)
}

/// An empty unit repeats to nothing whatever the count, so it never loops over
/// the count.
fn repetition_shape(unit_len: usize, count: &Int) -> DogeResult<(usize, usize)> {
    if unit_len == 0 || count.is_negative() {
        return Ok((0, 0));
    }
    let copies = count.to_usize().ok_or_else(|| repetition_overflow(count))?;
    let total_len = unit_len
        .checked_mul(copies)
        .ok_or_else(|| repetition_overflow(count))?;
    Ok((copies, total_len))
}

/// Silently joining an exact Decimal with an inexact Float would corrupt the
/// exact value, so the user must convert one side explicitly.
fn mix_float_decimal(sym: &str, a: &Value, b: &Value) -> DogeError {
    DogeError::type_error(format!(
        "cannot {sym} {} and {}: Decimal is exact and Float is not",
        a.describe(),
        b.describe()
    ))
    .with_hint("convert one with dec() or float()")
}

/// The two operands as Decimals when either is one (and neither is a Float),
/// `None` when neither is a Decimal.
fn decimal_operands(
    sym: &str,
    a: &Value,
    b: &Value,
) -> DogeResult<Option<(BigDecimal, BigDecimal)>> {
    if !is_decimal(a) && !is_decimal(b) {
        return Ok(None);
    }
    if is_float(a) || is_float(b) {
        return Err(mix_float_decimal(sym, a, b));
    }
    match (as_decimal(a), as_decimal(b)) {
        (Some(x), Some(y)) => Ok(Some((x, y))),
        _ => Err(type_err_binop(sym, a, b)),
    }
}

/// For `+`/`-`/`*` once the type-specific arms are ruled out: exact Decimal math
/// when a Decimal is involved, otherwise Float promotion.
fn numeric_binop(
    sym: &str,
    a: &Value,
    b: &Value,
    dec_op: impl Fn(BigDecimal, BigDecimal) -> DogeResult<BigDecimal>,
    float_op: impl Fn(f64, f64) -> f64,
) -> DogeResult {
    if let Some((x, y)) = decimal_operands(sym, a, b)? {
        return dec_op(x, y).map(Value::decimal);
    }
    match float_operands(sym, a, b)? {
        Some((x, y)) => Ok(Value::Float(float_op(x, y))),
        None => Err(type_err_binop(sym, a, b)),
    }
}

fn is_error(v: &Value) -> bool {
    matches!(v, Value::Object(o) if o.borrow().error.is_some())
}

/// An Error is the one non-Str that joins a Str, because its payload is text:
/// it joins as the text it shows, through its class's `show` hook when there
/// is one, so `"caught: " + err` reads the same as `"caught: {err}"`.
pub fn add(a: &Value, b: &Value, engine: &mut dyn Engine) -> DogeResult {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => int_add(x, y).map(Value::Int),
        (Value::Str(x), Value::Str(y)) => Ok(Value::str(concat(x, y))),
        (Value::Bytes(x), Value::Bytes(y)) => Ok(Value::bytes([&x[..], &y[..]].concat())),
        (Value::Str(x), other) if is_error(other) => {
            Ok(Value::str(concat(x, &display(other, engine)?)))
        }
        (other, Value::Str(y)) if is_error(other) => {
            Ok(Value::str(concat(&display(other, engine)?, y)))
        }
        (Value::List(x), Value::List(y)) => {
            let mut joined = x.borrow().clone();
            joined.extend(y.borrow().iter().cloned());
            Ok(Value::list(joined))
        }
        _ => numeric_binop(
            "+",
            a,
            b,
            |x, y| decimal_sum("the result of +", x, y, |x, y| x + y),
            |x, y| x + y,
        ),
    }
}

fn concat(x: &str, y: &str) -> String {
    [x, y].concat()
}

/// `slot += rhs`, where `old` is what the statement read from `slot` before
/// evaluating `rhs`. When `slot` still holds that same Str or List and nothing
/// else shares it, the text or items are appended in place, so building a
/// value piece by piece costs time proportional to its final length. On an
/// error `slot` keeps its value. It runs no hook: an Error beside a Str goes
/// through [`shown_operands`] first.
pub fn add_assign(slot: &mut Value, old: Value, rhs: &Value) -> DogeResult<()> {
    if !same_payload(slot, &old) {
        *slot = add(&old, rhs, &mut NoHooks)?;
        return Ok(());
    }
    drop(old);
    match (&mut *slot, rhs) {
        (Value::Str(text), Value::Str(tail)) => text.push_str(tail),
        (Value::List(items), Value::List(more)) => match items.get_mut() {
            Some(own) => own.extend(more.borrow().iter().cloned()),
            None => *slot = add(slot, rhs, &mut NoHooks)?,
        },
        _ => *slot = add(slot, rhs, &mut NoHooks)?,
    }
    Ok(())
}

/// The operands of `name += tail` with an Error beside a Str replaced by the
/// text it shows, so that [`add_assign`], which holds the variable and so can
/// run no hook, joins what [`add`] would. Any other pair comes back as it is.
pub fn shown_operands(
    old: Value,
    tail: Value,
    engine: &mut dyn Engine,
) -> DogeResult<(Value, Value)> {
    Ok(match (&old, &tail) {
        (Value::Str(_), error) if is_error(error) => {
            let shown = Value::str(display(error, engine)?);
            (old, shown)
        }
        (error, Value::Str(_)) if is_error(error) => (Value::str(display(error, engine)?), tail),
        _ => (old, tail),
    })
}

fn same_payload(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => x.ptr_eq(y),
        (Value::List(x), Value::List(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}

/// Difference on two Sets.
pub fn sub(a: &Value, b: &Value) -> DogeResult {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return int_sub(x, y).map(Value::Int);
    }
    if let Some(difference) = super::sets::set_binop(super::sets::SetOp::Difference, a, b) {
        return difference;
    }
    numeric_binop(
        "-",
        a,
        b,
        |x, y| decimal_sum("the result of -", x, y, |x, y| x - y),
        |x, y| x - y,
    )
}

/// Str/List repetition accepts the Int on either side.
pub fn mul(a: &Value, b: &Value) -> DogeResult {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => return int_mul(x, y).map(Value::Int),
        (Value::Str(text), Value::Int(count)) | (Value::Int(count), Value::Str(text)) => {
            let (copies, total_len) = repetition_shape(text.len(), count)?;
            let mut repeated = String::new();
            repeated
                .try_reserve_exact(total_len)
                .map_err(|_| repetition_overflow(count))?;
            for _ in 0..copies {
                repeated.push_str(text);
            }
            return Ok(Value::str(repeated));
        }
        (Value::List(items), Value::Int(count)) | (Value::Int(count), Value::List(items)) => {
            let items = items.borrow();
            let (copies, total_len) = repetition_shape(items.len(), count)?;
            let mut repeated = Vec::new();
            repeated
                .try_reserve_exact(total_len)
                .map_err(|_| repetition_overflow(count))?;
            for _ in 0..copies {
                repeated.extend(items.iter().cloned());
            }
            return Ok(Value::list(repeated));
        }
        _ => {}
    }
    numeric_binop(
        "*",
        a,
        b,
        |x, y| decimal_product("the result of *", &x, &y),
        |x, y| x * y,
    )
}

/// Always a Float for integers (`5 / 2 == 2.5`), the exact quotient rounded
/// once; exact for Decimals up to their division precision.
pub fn div(a: &Value, b: &Value) -> DogeResult {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        return int_quotient(x, y).map(Value::Float);
    }
    if let Some((x, y)) = decimal_operands("/", a, b)? {
        return decimal_quotient(&x, &y).map(Value::decimal);
    }
    match float_operands("/", a, b)? {
        Some((_, 0.0)) => Err(div_by_zero("/")),
        Some((x, y)) => Ok(Value::Float(x / y)),
        None => Err(type_err_binop("/", a, b)),
    }
}

/// The floored quotient and the remainder of `a / b`, which takes the sign of
/// `b`, so `a == (a // b) * b + a % b`.
fn divmod(sym: &str, a: &Value, b: &Value) -> DogeResult<(Value, Value)> {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        let (q, r) = int_divmod(x, y).ok_or_else(|| div_by_zero(sym))?;
        return Ok((Value::Int(q), Value::Int(r)));
    }
    if let Some((x, y)) = decimal_operands(sym, a, b)? {
        let (q, r) = decimal_divmod(sym, &x, &y)?;
        return Ok((Value::decimal(q), Value::decimal(r)));
    }
    match float_operands(sym, a, b)? {
        Some((_, 0.0)) => Err(div_by_zero(sym)),
        Some((x, y)) => {
            let (q, r) = float_divmod(x, y);
            Ok((Value::Float(q), Value::Float(r)))
        }
        None => Err(type_err_binop(sym, a, b)),
    }
}

/// The quotient comes from the IEEE remainder (`fmod`), the way established
/// implementations do it, so it agrees with `%`: `1 // 0.1` is `9.0` because
/// `1 % 0.1` is just under `0.1`. A zero remainder takes the divisor's sign.
fn float_divmod(x: f64, y: f64) -> (f64, f64) {
    let mut rem = x % y;
    let mut quotient = (x - rem) / y;
    if rem == 0.0 {
        rem = 0.0f64.copysign(y);
    } else if (rem < 0.0) != (y < 0.0) {
        rem += y;
        quotient -= 1.0;
    }
    let floored = if quotient == 0.0 {
        0.0f64.copysign(x / y)
    } else {
        let floor = quotient.floor();
        if quotient - floor > 0.5 {
            floor + 1.0
        } else {
            floor
        }
    };
    (floored, rem)
}

/// Int//Int is an Int, Decimal//Decimal a whole Decimal, and any Float operand
/// gives a whole Float.
pub fn floordiv(a: &Value, b: &Value) -> DogeResult {
    divmod("//", a, b).map(|(q, _)| q)
}

/// The result takes the sign of the divisor, so `a == (a // b) * b + (a % b)`.
pub fn rem(a: &Value, b: &Value) -> DogeResult {
    divmod("%", a, b).map(|(_, r)| r)
}

/// An Int or Decimal base with a non-negative Int exponent stays exact; an Int
/// to a negative Int is the exact reciprocal rounded once to a Float, and any
/// Float operand gives a Float. `0 ** <negative>` is a catchable
/// `DivisionByZero`.
pub fn pow(a: &Value, b: &Value) -> DogeResult {
    match (a, b) {
        (Value::Int(base), Value::Int(exp)) if !exp.is_negative() => {
            int_pow(base, exp).map(Value::Int)
        }
        // Only negative Int exponents reach here, so a zero base diverges.
        (Value::Int(base), Value::Int(_)) if base.is_zero() => Err(div_by_zero("**")),
        (Value::Int(base), Value::Int(exp)) => Ok(Value::Float(int_negative_power(base, exp))),
        (Value::Decimal(base), Value::Int(exp)) if !exp.is_negative() => {
            decimal_pow(base, exp).map(Value::decimal)
        }
        _ if is_numeric(a) && (is_decimal(a) || is_decimal(b)) => {
            Err(DogeError::type_error(format!(
                "cannot raise {} to {}: a Decimal power needs a non-negative Int exponent",
                a.describe(),
                b.describe()
            )))
        }
        _ => match float_operands("**", a, b)? {
            Some((x, y)) if x == 0.0 && y < 0.0 => Err(div_by_zero("**")),
            Some((x, y)) => Ok(Value::Float(x.powf(y))),
            None => Err(type_err_binop("**", a, b)),
        },
    }
}

pub fn neg(a: &Value) -> DogeResult {
    match a {
        Value::Int(n) => Ok(Value::Int(int_neg(n))),
        Value::Float(f) => Ok(Value::Float(-f)),
        Value::Decimal(d) => Ok(Value::decimal(-BigDecimal::clone(d))),
        _ => Err(DogeError::type_error(format!(
            "cannot negate {}",
            a.describe()
        ))),
    }
}

pub fn not_(a: &Value) -> DogeResult {
    Ok(Value::Bool(!a.truthy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn float_divmod_of(x: f64, y: f64) -> (f64, f64) {
        float_divmod(x, y)
    }

    #[test]
    fn float_floor_division_agrees_with_the_remainder() {
        assert_eq!(float_divmod_of(1.0, 0.1), (9.0, 0.09999999999999995));
        for (x, y) in [
            (7.5, 2.0),
            (-7.5, 2.0),
            (7.5, -2.0),
            (-7.5, -2.0),
            (0.3, 0.1),
            (1e300, 3e-5),
        ] {
            let (q, r) = float_divmod_of(x, y);
            assert_eq!(q, q.floor(), "{x} // {y}");
            assert!((q * y + r - x).abs() <= x.abs() * 1e-15, "{x} // {y}");
            assert!(r == 0.0 || (r < 0.0) == (y < 0.0), "{x} % {y}");
        }
        assert_eq!(float_divmod_of(-4.0, 2.0).1.to_bits(), 0.0f64.to_bits());
        assert_eq!(float_divmod_of(4.0, -2.0).1.to_bits(), (-0.0f64).to_bits());
        assert_eq!(float_divmod_of(-1.0, f64::INFINITY), (-1.0, f64::INFINITY));
    }

    #[test]
    fn appending_to_an_unshared_str_reuses_it() {
        let mut slot = Value::str("wow");
        for _ in 0..3 {
            let old = slot.clone();
            add_assign(&mut slot, old, &Value::str("!")).unwrap();
        }
        assert_eq!(slot.to_string(), "wow!!!");
        let kept = slot.clone();
        let old = slot.clone();
        add_assign(&mut slot, old, &Value::str("?")).unwrap();
        assert_eq!(
            (kept.to_string(), slot.to_string()),
            ("wow!!!".into(), "wow!!!?".into())
        );
        let old = slot.clone();
        assert!(add_assign(&mut slot, old, &Value::int(1)).is_err());
        assert_eq!(slot.to_string(), "wow!!!?");
    }

    #[test]
    fn appending_uses_the_value_read_before_the_right_side() {
        let mut slot = Value::str("a");
        let old = slot.clone();
        slot = Value::str("changed");
        add_assign(&mut slot, old, &Value::str("b")).unwrap();
        assert_eq!(slot.to_string(), "ab");
        let mut xs = Value::list(vec![Value::int(1)]);
        let alias = xs.clone();
        let old = xs.clone();
        add_assign(&mut xs, old, &Value::list(vec![Value::int(2)])).unwrap();
        assert_eq!(
            (alias.to_string(), xs.to_string()),
            ("[1]".into(), "[1, 2]".into())
        );
        let old = xs.clone();
        let same = xs.clone();
        add_assign(&mut xs, old, &same).unwrap();
        assert_eq!(xs.to_string(), "[1, 2, 1, 2]");
    }
}
