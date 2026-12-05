use bigdecimal::ToPrimitive;
use num_bigint::BigInt;

use super::sets::{set_binop, SetOp};
use super::size::{check_int_bits, shift_bits, too_large};
use crate::display::brief_int;
use crate::error::{DogeError, DogeResult};
use crate::value::{Int, Value};

const SHIFT_HINT: &str = "use a smaller shift count";

fn int_pair<'a>(sym: &str, a: &'a Value, b: &'a Value) -> DogeResult<(&'a Int, &'a Int)> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Ok((x, y)),
        _ => Err(DogeError::type_error(format!(
            "cannot {sym} {} and {} (bitwise operators need Ints)",
            a.describe(),
            b.describe()
        ))),
    }
}

/// `small` on two machine words, else `big` on the full values.
fn bitwise(
    sym: &str,
    a: &Value,
    b: &Value,
    small: fn(i64, i64) -> i64,
    big: fn(&BigInt, &BigInt) -> BigInt,
) -> DogeResult {
    let (x, y) = int_pair(sym, a, b)?;
    Ok(Value::int(match (x.small(), y.small()) {
        (Some(p), Some(q)) => Int::from(small(p, q)),
        _ => Int::from(big(&x.big(), &y.big())),
    }))
}

fn check_shift_count(y: &Int) -> DogeResult<()> {
    if y.is_negative() {
        return Err(DogeError::value_error(format!(
            "cannot shift by {}: the shift count must be 0 or more",
            brief_int(y)
        )));
    }
    Ok(())
}

/// Intersection on two Sets.
pub fn bitand(a: &Value, b: &Value) -> DogeResult {
    set_binop(SetOp::Intersection, a, b)
        .unwrap_or_else(|| bitwise("&", a, b, |p, q| p & q, |p, q| p & q))
}

/// Union on two Sets.
pub fn bitor(a: &Value, b: &Value) -> DogeResult {
    set_binop(SetOp::Union, a, b).unwrap_or_else(|| bitwise("|", a, b, |p, q| p | q, |p, q| p | q))
}

/// Symmetric difference on two Sets.
pub fn bitxor(a: &Value, b: &Value) -> DogeResult {
    set_binop(SetOp::SymmetricDifference, a, b)
        .unwrap_or_else(|| bitwise("^", a, b, |p, q| p ^ q, |p, q| p ^ q))
}

/// Never drops significant bits. A negative count is a catchable `ValueError`;
/// a result past the size limit an `Overflow`.
pub fn shl(a: &Value, b: &Value) -> DogeResult {
    let (x, y) = int_pair("<<", a, b)?;
    check_shift_count(y)?;
    if x.is_zero() {
        return Ok(Value::int(0));
    }
    if let (Some(n), Some(count @ 0..=63)) = (x.small(), y.small()) {
        return Ok(Value::int(i128::from(n) << count));
    }
    check_int_bits(shift_bits(x, y), "the result of <<", SHIFT_HINT)?;
    let n = y
        .to_usize()
        .ok_or_else(|| too_large("the result of <<", SHIFT_HINT))?;
    Ok(Value::int(&*x.big() << n))
}

/// Arithmetic: a count larger than the value's bits saturates to the sign fill,
/// `0` or `-1`.
pub fn shr(a: &Value, b: &Value) -> DogeResult {
    let (x, y) = int_pair(">>", a, b)?;
    check_shift_count(y)?;
    if let Some(n) = x.small() {
        let count = y.to_u32().map_or(63, |c| c.min(63));
        return Ok(Value::int(n >> count));
    }
    // A count that doesn't fit a `usize` shifts every bit out; the result is the
    // sign fill without materializing an absurd shift.
    match y.to_usize() {
        Some(n) => Ok(Value::int(&*x.big() >> n)),
        None => Ok(Value::int(if x.is_negative() { -1 } else { 0 })),
    }
}

pub fn bitnot(a: &Value) -> DogeResult {
    match a {
        Value::Int(n) => Ok(Value::int(match n.small() {
            Some(m) => Int::from(!m),
            None => Int::from(!n.to_bigint()),
        })),
        _ => Err(DogeError::type_error(format!(
            "cannot ~ {} (bitwise NOT needs an Int)",
            a.describe()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::ops::compare::values_equal;

    fn int(n: i64) -> Value {
        Value::int(n)
    }

    #[test]
    fn basic_bitwise() {
        assert!(values_equal(
            &bitand(&int(0b1100), &int(0b1010)).unwrap(),
            &int(0b1000)
        ));
        assert!(values_equal(
            &bitor(&int(0b1100), &int(0b1010)).unwrap(),
            &int(0b1110)
        ));
        assert!(values_equal(
            &bitxor(&int(0b1100), &int(0b1010)).unwrap(),
            &int(0b0110)
        ));
        assert!(values_equal(&bitnot(&int(0)).unwrap(), &int(-1)));
        assert!(values_equal(&bitnot(&int(5)).unwrap(), &int(-6)));
    }

    #[test]
    fn shifts() {
        assert!(values_equal(&shl(&int(1), &int(4)).unwrap(), &int(16)));
        assert!(values_equal(&shr(&int(16), &int(4)).unwrap(), &int(1)));
        assert!(values_equal(&shr(&int(-8), &int(1)).unwrap(), &int(-4)));
        assert!(values_equal(&shr(&int(-8), &int(200)).unwrap(), &int(-1)));
        assert!(values_equal(&shr(&int(8), &int(200)).unwrap(), &int(0)));
    }

    #[test]
    fn left_shift_grows_instead_of_overflowing() {
        let two_pow_64: BigInt = BigInt::from(1) << 64u32;
        assert!(values_equal(
            &shl(&int(1), &int(64)).unwrap(),
            &Value::int(two_pow_64)
        ));
    }

    #[test]
    fn shift_errors() {
        assert_eq!(
            shl(&int(-1), &int(-1)).unwrap_err().kind,
            ErrorKind::ValueError
        );
        assert_eq!(
            shr(&int(1), &int(-1)).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn non_int_is_a_type_error() {
        assert_eq!(
            bitand(&int(1), &Value::str("x")).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            bitnot(&Value::str("x")).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }
}
