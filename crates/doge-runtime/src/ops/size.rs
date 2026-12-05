//! The bignum crates abort the process when an allocation fails, so a result too
//! large for memory must be refused before it is computed, from a cheap upper
//! bound on its size. Every function here returns such a bound.

use bigdecimal::{BigDecimal, ToPrimitive};
use num_bigint::BigInt;

use crate::error::{DogeError, DogeResult};
use crate::value::Int;

/// The largest Int magnitude, in bits: 32 MiB.
pub(crate) const MAX_INT_BITS: u64 = 1 << 28;

/// Digits written out in full (integer part plus fraction), on the same 32 MiB
/// budget as [`MAX_INT_BITS`].
pub(crate) const MAX_DECIMAL_DIGITS: u64 =
    (MAX_INT_BITS as u128 * MILLION / BITS_PER_DIGIT_MILLIONTHS) as u64;

const BITS_PER_MIB: u64 = 8 * 1024 * 1024;
const MILLION: u128 = 1_000_000;

/// log2(10) in millionths, rounded up so a digit count never underestimates bits.
const BITS_PER_DIGIT_MILLIONTHS: u128 = 3_321_929;

/// log10(2) in millionths, rounded up so a bit count never underestimates digits.
const DIGITS_PER_BIT_MILLIONTHS: u128 = 301_030;

/// `what` names the result ("the result of **"); `hint` is the concrete way out.
#[cold]
#[inline(never)]
pub(crate) fn too_large(what: &str, hint: &'static str) -> DogeError {
    DogeError::overflow(format!(
        "{what} would be larger than {} MiB (about {} million digits), the size limit for one number",
        MAX_INT_BITS / BITS_PER_MIB,
        u128::from(MAX_DECIMAL_DIGITS) / MILLION
    ))
    .with_hint(hint)
}

pub(crate) fn check_int_bits(bits: u128, what: &str, hint: &'static str) -> DogeResult<()> {
    if bits > u128::from(MAX_INT_BITS) {
        Err(too_large(what, hint))
    } else {
        Ok(())
    }
}

pub(crate) fn check_decimal_digits(digits: u128, what: &str, hint: &'static str) -> DogeResult<()> {
    if digits > u128::from(MAX_DECIMAL_DIGITS) {
        Err(too_large(what, hint))
    } else {
        Ok(())
    }
}

/// Saturating: anything that large is already far past the limit.
fn saturating_u128(n: &Int) -> u128 {
    n.to_u128().unwrap_or(u128::MAX)
}

/// Also for `x - y`.
pub(crate) fn sum_bits(x: &Int, y: &Int) -> u128 {
    u128::from(x.bits().max(y.bits())) + 1
}

pub(crate) fn product_bits(x: &Int, y: &Int) -> u128 {
    u128::from(x.bits()).saturating_add(u128::from(y.bits()))
}

/// `count` must be non-negative.
pub(crate) fn shift_bits(x: &Int, count: &Int) -> u128 {
    u128::from(x.bits()).saturating_add(saturating_u128(count))
}

/// `exp` must be non-negative. A base of 0 or ±1 never grows.
pub(crate) fn power_bits(base: &Int, exp: &Int) -> u128 {
    if base.bits() <= 1 {
        return 1;
    }
    u128::from(base.bits()).saturating_mul(saturating_u128(exp))
}

/// Bits in an Int parsed from `len` decimal characters.
pub(crate) fn decimal_text_bits(len: usize) -> u128 {
    ((len as u128).saturating_mul(BITS_PER_DIGIT_MILLIONTHS) / MILLION).saturating_add(1)
}

fn int_digits(m: &BigInt) -> u128 {
    (u128::from(m.bits()).saturating_mul(DIGITS_PER_BIT_MILLIONTHS) / MILLION).saturating_add(1)
}

/// The integer part plus the fraction. This, not the unscaled integer alone,
/// bounds the work of aligning two Decimals or rounding one to an Int.
fn written_digits(digits: u128, scale: i128) -> u128 {
    let digits = i128::try_from(digits).unwrap_or(i128::MAX);
    let whole = digits.saturating_sub(scale).max(0);
    let fraction = scale.max(0);
    whole.saturating_add(fraction).unsigned_abs()
}

fn parts(d: &BigDecimal) -> (u128, i128) {
    let (m, scale) = d.as_bigint_and_scale();
    (int_digits(&m), i128::from(scale))
}

pub(crate) fn decimal_digits(d: &BigDecimal) -> u128 {
    let (digits, scale) = parts(d);
    written_digits(digits, scale)
}

/// Also for `x - y`. Both operands are aligned to the larger scale first.
pub(crate) fn decimal_sum_digits(x: &BigDecimal, y: &BigDecimal) -> u128 {
    let (x_digits, x_scale) = parts(x);
    let (y_digits, y_scale) = parts(y);
    let scale = x_scale.max(y_scale);
    let aligned =
        |digits: u128, own: i128| digits.saturating_add(scale.saturating_sub(own).unsigned_abs());
    let digits = aligned(x_digits, x_scale)
        .max(aligned(y_digits, y_scale))
        .saturating_add(1);
    written_digits(digits, scale)
}

pub(crate) fn decimal_product_digits(x: &BigDecimal, y: &BigDecimal) -> u128 {
    let (x_digits, x_scale) = parts(x);
    let (y_digits, y_scale) = parts(y);
    written_digits(
        x_digits.saturating_add(y_digits),
        x_scale.saturating_add(y_scale),
    )
}

/// `exp` must be non-negative: the unscaled integer is raised to `exp` and the
/// scale multiplied by it.
pub(crate) fn decimal_power_digits(base: &BigDecimal, exp: &Int) -> u128 {
    let (m, scale) = base.as_bigint_and_scale();
    let exp = saturating_u128(exp);
    let digits = if m.bits() <= 1 {
        1
    } else {
        int_digits(&m).saturating_mul(exp)
    };
    let scale = i128::from(scale).saturating_mul(i128::try_from(exp).unwrap_or(i128::MAX));
    written_digits(digits, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(s: &str) -> BigDecimal {
        s.parse().unwrap()
    }

    fn int(n: impl Into<Int>) -> Int {
        n.into()
    }

    #[test]
    fn the_decimal_limit_spends_the_same_budget_as_the_int_limit() {
        assert_eq!(MAX_INT_BITS / BITS_PER_MIB, 32);
        assert_eq!(MAX_DECIMAL_DIGITS, 80_807_102);
    }

    #[test]
    fn int_bounds_never_underestimate() {
        let big = BigInt::from(1) << 1000u32;
        let small = BigInt::from(255);
        let (big_int, small_int) = (int(big.clone()), int(small.clone()));
        assert!(sum_bits(&big_int, &big_int) >= u128::from((&big + &big).bits()));
        assert!(product_bits(&big_int, &small_int) >= u128::from((&big * &small).bits()));
        assert!(shift_bits(&small_int, &int(70)) >= u128::from((&small << 70u32).bits()));
        let power = num_bigint::BigInt::from(255).pow(300u32);
        assert!(power_bits(&small_int, &int(300)) >= u128::from(power.bits()));
        assert!(decimal_text_bits(30) >= u128::from(BigInt::from(10).pow(30u32).bits()));
    }

    #[test]
    fn unit_bases_never_grow() {
        let huge = int(BigInt::from(1) << 200u32);
        assert_eq!(power_bits(&int(0), &huge), 1);
        assert_eq!(power_bits(&int(-1), &huge), 1);
        assert_eq!(decimal_power_digits(&dec("-1"), &huge), 1);
    }

    #[test]
    fn decimal_digits_count_the_written_form() {
        assert!(decimal_digits(&dec("123.45")) >= 5);
        assert!(decimal_digits(&dec("0.001")) >= 3);
        assert!(decimal_digits(&dec("1e100")) >= 101);
        let far_apart = decimal_sum_digits(&dec("1e50"), &dec("1e-50"));
        assert!(far_apart >= 101);
        assert!(decimal_product_digits(&dec("1.5"), &dec("2.25")) >= 4);
        assert!(decimal_power_digits(&dec("0.5"), &int(40)) >= 40);
    }

    #[test]
    fn saturated_estimates_are_refused() {
        let enormous = int(BigInt::from(1) << 300u32);
        assert!(check_int_bits(power_bits(&int(2), &enormous), "x", "y").is_err());
        assert!(check_int_bits(shift_bits(&int(1), &enormous), "x", "y").is_err());
        assert!(
            check_decimal_digits(decimal_power_digits(&dec("0.5"), &enormous), "x", "y").is_err()
        );
        assert!(check_int_bits(u128::from(MAX_INT_BITS), "x", "y").is_ok());
        assert!(check_int_bits(u128::from(MAX_INT_BITS) + 1, "x", "y").is_err());
    }
}
