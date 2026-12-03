use bigdecimal::{BigDecimal, Pow, RoundingMode, Signed, ToPrimitive, Zero};
use num_bigint::BigInt;

use super::float::{float_operands, int_negative_power, int_quotient};
use super::size::{
    check_decimal_digits, check_int_bits, decimal_digits, decimal_power_digits,
    decimal_product_digits, decimal_sum_digits, power_bits, product_bits, sum_bits, too_large,
};
use super::{as_decimal, is_decimal, is_float, is_numeric};
use crate::display::brief_int;
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

const SMALLER_HINT: &str = "use smaller numbers, or a Float if an approximate answer is enough";
const POWER_HINT: &str = "use a smaller exponent, or a Float if an approximate answer is enough";

fn type_err_binop(sym: &str, a: &Value, b: &Value) -> DogeError {
    DogeError::type_error(format!(
        "cannot {sym} {} and {}",
        a.describe(),
        b.describe()
    ))
}

fn div_by_zero(sym: &str) -> DogeError {
    DogeError::division_by_zero(format!("cannot {sym} by zero"))
}

fn repetition_overflow(count: &BigInt) -> DogeError {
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
fn repetition_shape(unit_len: usize, count: &BigInt) -> DogeResult<(usize, usize)> {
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
        "cannot {sym} {} and {}: Decimal is exact and Float is not, so convert one with dec() or float()",
        a.describe(),
        b.describe()
    ))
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
    if is_decimal(a) || is_decimal(b) {
        if is_float(a) || is_float(b) {
            return Err(mix_float_decimal(sym, a, b));
        }
        return match (as_decimal(a), as_decimal(b)) {
            (Some(x), Some(y)) => dec_op(x, y).map(Value::decimal),
            _ => Err(type_err_binop(sym, a, b)),
        };
    }
    match float_operands(sym, a, b)? {
        Some((x, y)) => Ok(Value::Float(float_op(x, y))),
        None => Err(type_err_binop(sym, a, b)),
    }
}

/// Truncates toward zero, then nudges down one when the remainder is non-zero
/// and the signs differ.
fn bigint_floordiv(x: &BigInt, y: &BigInt) -> BigInt {
    let q = x / y;
    let r = x % y;
    if !r.is_zero() && (r.is_negative() != y.is_negative()) {
        q - BigInt::from(1)
    } else {
        q
    }
}

fn decimal_sum(
    what: &str,
    x: BigDecimal,
    y: BigDecimal,
    op: fn(BigDecimal, BigDecimal) -> BigDecimal,
) -> DogeResult<BigDecimal> {
    check_decimal_digits(decimal_sum_digits(&x, &y), what, SMALLER_HINT)?;
    Ok(op(x, y))
}

fn decimal_product(what: &str, x: &BigDecimal, y: &BigDecimal) -> DogeResult<BigDecimal> {
    check_decimal_digits(decimal_product_digits(x, y), what, SMALLER_HINT)?;
    Ok(x * y)
}

/// The quotient keeps a bounded number of significant digits, so it is cheap to
/// compute and is size-checked afterwards: dividing by a tiny Decimal can still
/// push its written form past the limit.
fn decimal_quotient(what: &str, x: &BigDecimal, y: &BigDecimal) -> DogeResult<BigDecimal> {
    let quotient = x / y;
    check_decimal_digits(decimal_digits(&quotient), what, SMALLER_HINT)?;
    Ok(quotient)
}

fn decimal_floordiv(what: &str, x: &BigDecimal, y: &BigDecimal) -> DogeResult<BigDecimal> {
    Ok(decimal_quotient(what, x, y)?.with_scale_round(0, RoundingMode::Floor))
}

/// Refused before computing when the result would pass the size limit. A base
/// of 0 or ±1 is answered directly, so any exponent works there.
fn int_pow(base: &BigInt, exp: &BigInt) -> DogeResult<BigInt> {
    if base.is_zero() {
        return Ok(BigInt::from(u8::from(exp.is_zero())));
    }
    if base.bits() == 1 {
        let flips_sign = base.is_negative() && exp.bit(0);
        return Ok(BigInt::from(if flips_sign { -1 } else { 1 }));
    }
    check_int_bits(power_bits(base, exp), "the result of **", POWER_HINT)?;
    let e = exp
        .to_u32()
        .ok_or_else(|| too_large("the result of **", POWER_HINT))?;
    Ok(Pow::pow(base, e))
}

/// Raises the unscaled integer and multiplies the scale, the same value repeated
/// multiplication gives but in logarithmic time.
fn decimal_pow(base: &BigDecimal, exp: &BigInt) -> DogeResult<BigDecimal> {
    if base.is_one_quickcheck() == Some(true) {
        return Ok(BigDecimal::from(1));
    }
    check_decimal_digits(
        decimal_power_digits(base, exp),
        "the result of **",
        POWER_HINT,
    )?;
    let (unscaled, scale) = base.as_bigint_and_scale();
    let digits = int_pow(&unscaled, exp)?;
    let scale = if scale == 0 {
        0
    } else {
        exp.to_i64()
            .and_then(|e| scale.checked_mul(e))
            .ok_or_else(|| too_large("the result of **", POWER_HINT))?
    };
    Ok(BigDecimal::new(digits, scale))
}

pub fn add(a: Value, b: Value) -> DogeResult {
    match (&a, &b) {
        (Value::Int(x), Value::Int(y)) => {
            check_int_bits(sum_bits(x, y), "the result of +", SMALLER_HINT)?;
            Ok(Value::int(x + y))
        }
        (Value::Str(x), Value::Str(y)) => Ok(Value::str(format!("{x}{y}"))),
        (Value::Bytes(x), Value::Bytes(y)) => {
            let mut joined = Vec::with_capacity(x.len() + y.len());
            joined.extend_from_slice(x);
            joined.extend_from_slice(y);
            Ok(Value::bytes(joined))
        }
        // An Error is the one non-Str that joins a Str, because its payload is
        // text: `"caught: " + err` reads the same as barking the error.
        (Value::Str(x), Value::Error(e)) => Ok(Value::str(format!("{x}{}", e.message))),
        (Value::Error(e), Value::Str(y)) => Ok(Value::str(format!("{}{y}", e.message))),
        (Value::List(x), Value::List(y)) => {
            let mut joined = x.borrow().clone();
            joined.extend(y.borrow().iter().cloned());
            Ok(Value::list(joined))
        }
        _ => numeric_binop(
            "+",
            &a,
            &b,
            |x, y| decimal_sum("the result of +", x, y, |x, y| x + y),
            |x, y| x + y,
        ),
    }
}

pub fn sub(a: Value, b: Value) -> DogeResult {
    if let (Value::Int(x), Value::Int(y)) = (&a, &b) {
        check_int_bits(sum_bits(x, y), "the result of -", SMALLER_HINT)?;
        return Ok(Value::int(x - y));
    }
    numeric_binop(
        "-",
        &a,
        &b,
        |x, y| decimal_sum("the result of -", x, y, |x, y| x - y),
        |x, y| x - y,
    )
}

/// Str/List repetition accepts the Int on either side.
pub fn mul(a: Value, b: Value) -> DogeResult {
    match (&a, &b) {
        (Value::Int(x), Value::Int(y)) => {
            check_int_bits(product_bits(x, y), "the result of *", SMALLER_HINT)?;
            return Ok(Value::int(x * y));
        }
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
        &a,
        &b,
        |x, y| decimal_product("the result of *", &x, &y),
        |x, y| x * y,
    )
}

/// Always a Float for integers (`5 / 2 == 2.5`), the exact quotient rounded
/// once; exact for Decimals.
pub fn div(a: Value, b: Value) -> DogeResult {
    if let (Value::Int(x), Value::Int(y)) = (&a, &b) {
        if y.is_zero() {
            return Err(div_by_zero("/"));
        }
        return int_quotient(x, y).map(Value::Float);
    }
    if is_decimal(&a) || is_decimal(&b) {
        if is_float(&a) || is_float(&b) {
            return Err(mix_float_decimal("/", &a, &b));
        }
        return match (as_decimal(&a), as_decimal(&b)) {
            (Some(_), Some(y)) if y.is_zero() => Err(div_by_zero("/")),
            (Some(x), Some(y)) => decimal_quotient("the result of /", &x, &y).map(Value::decimal),
            _ => Err(type_err_binop("/", &a, &b)),
        };
    }
    match float_operands("/", &a, &b)? {
        Some((_, 0.0)) => Err(div_by_zero("/")),
        Some((x, y)) => Ok(Value::Float(x / y)),
        None => Err(type_err_binop("/", &a, &b)),
    }
}

/// Int//Int is an Int, Decimal//Decimal an integer-valued Decimal, and any Float
/// operand gives a floored Float.
pub fn floordiv(a: Value, b: Value) -> DogeResult {
    match (&a, &b) {
        (Value::Int(x), Value::Int(y)) => {
            if y.is_zero() {
                return Err(div_by_zero("//"));
            }
            Ok(Value::int(bigint_floordiv(x, y)))
        }
        _ if is_decimal(&a) || is_decimal(&b) => {
            if is_float(&a) || is_float(&b) {
                return Err(mix_float_decimal("//", &a, &b));
            }
            match (as_decimal(&a), as_decimal(&b)) {
                (Some(_), Some(y)) if y.is_zero() => Err(div_by_zero("//")),
                (Some(x), Some(y)) => {
                    decimal_floordiv("the result of //", &x, &y).map(Value::decimal)
                }
                _ => Err(type_err_binop("//", &a, &b)),
            }
        }
        _ => match float_operands("//", &a, &b)? {
            Some((_, 0.0)) => Err(div_by_zero("//")),
            Some((x, y)) => Ok(Value::Float((x / y).floor())),
            None => Err(type_err_binop("//", &a, &b)),
        },
    }
}

/// The result takes the sign of the divisor, so `a == (a // b) * b + (a % b)`.
pub fn rem(a: Value, b: Value) -> DogeResult {
    match (&a, &b) {
        (Value::Int(x), Value::Int(y)) => {
            if y.is_zero() {
                return Err(div_by_zero("%"));
            }
            let r = x % y;
            let m = if !r.is_zero() && (r.is_negative() != y.is_negative()) {
                r + y
            } else {
                r
            };
            Ok(Value::int(m))
        }
        _ if is_decimal(&a) || is_decimal(&b) => {
            if is_float(&a) || is_float(&b) {
                return Err(mix_float_decimal("%", &a, &b));
            }
            match (as_decimal(&a), as_decimal(&b)) {
                (Some(_), Some(y)) if y.is_zero() => Err(div_by_zero("%")),
                (Some(x), Some(y)) => {
                    let whole = decimal_floordiv("the result of %", &x, &y)?;
                    let multiple = decimal_product("the result of %", &whole, &y)?;
                    decimal_sum("the result of %", x, multiple, |x, y| x - y).map(Value::decimal)
                }
                _ => Err(type_err_binop("%", &a, &b)),
            }
        }
        _ => match float_operands("%", &a, &b)? {
            Some((_, 0.0)) => Err(div_by_zero("%")),
            Some((x, y)) => {
                let r = x % y;
                let m = if r != 0.0 && ((r < 0.0) != (y < 0.0)) {
                    r + y
                } else {
                    r
                };
                Ok(Value::Float(m))
            }
            None => Err(type_err_binop("%", &a, &b)),
        },
    }
}

/// An Int or Decimal base with a non-negative Int exponent stays exact; an Int
/// to a negative Int is the exact reciprocal rounded once to a Float, and any
/// Float operand gives a Float. `0 ** <negative>` is a catchable
/// `DivisionByZero`.
pub fn pow(a: Value, b: Value) -> DogeResult {
    match (&a, &b) {
        (Value::Int(base), Value::Int(exp)) if !exp.is_negative() => {
            int_pow(base, exp).map(Value::int)
        }
        // Only negative Int exponents reach here, so a zero base diverges.
        (Value::Int(base), Value::Int(_)) if base.is_zero() => Err(div_by_zero("**")),
        (Value::Int(base), Value::Int(exp)) => Ok(Value::Float(int_negative_power(base, exp))),
        (Value::Decimal(base), Value::Int(exp)) if !exp.is_negative() => {
            decimal_pow(base, exp).map(Value::decimal)
        }
        _ if is_numeric(&a) && (is_decimal(&a) || is_decimal(&b)) => {
            Err(DogeError::type_error(format!(
                "cannot raise {} to {}: a Decimal power needs a non-negative Int exponent",
                a.describe(),
                b.describe()
            )))
        }
        _ => match float_operands("**", &a, &b)? {
            Some((x, y)) if x == 0.0 && y < 0.0 => Err(div_by_zero("**")),
            Some((x, y)) => Ok(Value::Float(x.powf(y))),
            None => Err(type_err_binop("**", &a, &b)),
        },
    }
}

pub fn neg(a: Value) -> DogeResult {
    match &a {
        Value::Int(n) => Ok(Value::int(-n)),
        Value::Float(f) => Ok(Value::Float(-f)),
        Value::Decimal(d) => Ok(Value::decimal(-d)),
        _ => Err(DogeError::type_error(format!(
            "cannot negate {}",
            a.describe()
        ))),
    }
}

pub fn not_(a: Value) -> DogeResult {
    Ok(Value::Bool(!a.truthy()))
}
