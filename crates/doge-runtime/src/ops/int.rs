//! Int arithmetic. Two operands that fit an `i64` compute in machine words,
//! widened to `i128` where a result can outgrow them; everything else goes
//! through `BigInt` behind the size check of [`super::size`].

use num_bigint::BigInt;
use num_traits::{Pow, ToPrimitive};

use super::size::{check_int_bits, power_bits, product_bits, sum_bits, too_large};
use crate::error::DogeResult;
use crate::value::Int;

pub(super) const SMALLER_HINT: &str =
    "use smaller numbers, or a Float if an approximate answer is enough";
pub(super) const POWER_HINT: &str =
    "use a smaller exponent, or a Float if an approximate answer is enough";

pub(super) fn int_add(x: &Int, y: &Int) -> DogeResult<Int> {
    if let (Some(a), Some(b)) = (x.small(), y.small()) {
        if let Some(sum) = a.checked_add(b) {
            return Ok(Int::from(sum));
        }
    }
    check_int_bits(sum_bits(x, y), "the result of +", SMALLER_HINT)?;
    Ok(Int::from(&*x.big() + &*y.big()))
}

pub(super) fn int_sub(x: &Int, y: &Int) -> DogeResult<Int> {
    if let (Some(a), Some(b)) = (x.small(), y.small()) {
        if let Some(difference) = a.checked_sub(b) {
            return Ok(Int::from(difference));
        }
    }
    check_int_bits(sum_bits(x, y), "the result of -", SMALLER_HINT)?;
    Ok(Int::from(&*x.big() - &*y.big()))
}

pub(super) fn int_mul(x: &Int, y: &Int) -> DogeResult<Int> {
    if let (Some(a), Some(b)) = (x.small(), y.small()) {
        if let Some(product) = a.checked_mul(b) {
            return Ok(Int::from(product));
        }
    }
    check_int_bits(product_bits(x, y), "the result of *", SMALLER_HINT)?;
    Ok(Int::from(&*x.big() * &*y.big()))
}

pub(super) fn int_neg(x: &Int) -> Int {
    match x.small().and_then(i64::checked_neg) {
        Some(n) => Int::from(n),
        None => Int::from(-x.to_bigint()),
    }
}

/// The floored quotient and the remainder with the divisor's sign, so
/// `x == q * y + r`, or `None` when `y` is zero.
pub(super) fn int_divmod(x: &Int, y: &Int) -> Option<(Int, Int)> {
    if let Some((q, r)) = x
        .small()
        .zip(y.small())
        .and_then(|(a, b)| small_divmod(a, b))
    {
        return Some((Int::from(q), Int::from(r)));
    }
    let (q, r) = bigint_divmod(&x.big(), &y.big())?;
    Some((Int::from(q), Int::from(r)))
}

/// `None` when `b` is zero or the quotient leaves an `i64` (`i64::MIN // -1`).
fn small_divmod(a: i64, b: i64) -> Option<(i64, i64)> {
    let (q, r) = (a.checked_div(b)?, a.checked_rem(b)?);
    if r != 0 && (r < 0) != (b < 0) {
        Some((q.checked_sub(1)?, r.checked_add(b)?))
    } else {
        Some((q, r))
    }
}

/// Truncates toward zero, then steps the quotient down one when the remainder is
/// non-zero and the signs differ. `None` when `y` is zero.
pub(super) fn bigint_divmod(x: &BigInt, y: &BigInt) -> Option<(BigInt, BigInt)> {
    let q = x.checked_div(y)?;
    let r = x - &q * y;
    Some(
        if r.sign() != num_bigint::Sign::NoSign && (r.sign() != y.sign()) {
            (q - 1, r + y)
        } else {
            (q, r)
        },
    )
}

/// `exp` must be non-negative. Refused before computing when the result would
/// pass the size limit; a base of 0 or ±1 is answered directly, so any exponent
/// works there.
pub(super) fn int_pow(base: &Int, exp: &Int) -> DogeResult<Int> {
    if base.is_zero() {
        return Ok(Int::from(u8::from(exp.is_zero())));
    }
    if base.bits() == 1 {
        let flips_sign = base.is_negative() && exp.is_odd();
        return Ok(Int::from(if flips_sign { -1 } else { 1 }));
    }
    if let (Some(b), Some(e)) = (base.small(), exp.to_u32()) {
        if let Some(power) = b.checked_pow(e) {
            return Ok(Int::from(power));
        }
    }
    check_int_bits(power_bits(base, exp), "the result of **", POWER_HINT)?;
    let e = exp
        .to_u32()
        .ok_or_else(|| too_large("the result of **", POWER_HINT))?;
    Ok(Int::from(Pow::pow(&*base.big(), e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(n: i64) -> Int {
        Int::from(n)
    }

    #[test]
    fn machine_word_results_promote_instead_of_overflowing() {
        let max = int(i64::MAX);
        assert_eq!(
            int_add(&max, &int(1)).unwrap().to_string(),
            "9223372036854775808"
        );
        assert_eq!(
            int_sub(&int(i64::MIN), &int(1)).unwrap().to_string(),
            "-9223372036854775809"
        );
        assert_eq!(
            int_mul(&max, &max).unwrap().to_string(),
            "85070591730234615847396907784232501249"
        );
        let (q, r) = int_divmod(&int(i64::MIN), &int(-1)).unwrap();
        assert_eq!(
            (q.to_string().as_str(), r.to_string().as_str()),
            ("9223372036854775808", "0")
        );
        assert_eq!(
            int_pow(&int(3), &int(40)).unwrap().to_string(),
            "12157665459056928801"
        );
    }

    #[test]
    fn floored_division_on_both_forms_agrees() {
        let big = Int::from(BigInt::from(10).pow(30u32));
        for (a, b) in [(7, 2), (-7, 2), (7, -2), (-7, -2), (6, 3), (-6, 3)] {
            let (q, r) = int_divmod(&int(a), &int(b)).unwrap();
            let (bq, br) = bigint_divmod(&BigInt::from(a), &BigInt::from(b)).unwrap();
            assert_eq!((q.to_bigint(), r.to_bigint()), (bq, br), "{a} // {b}");
        }
        let (q, r) = int_divmod(&big, &int(-7)).unwrap();
        assert!(int_divmod(&big, &int(0)).is_none());
        assert!(int_divmod(&int(7), &int(0)).is_none());
        assert_eq!(q.to_bigint() * -7 + r.to_bigint(), big.to_bigint());
        assert!(r.is_negative());
    }
}
