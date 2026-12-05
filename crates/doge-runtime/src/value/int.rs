//! The `Int` payload. A value that fits an `i64` is stored inline, so ordinary
//! arithmetic never allocates; anything larger is a shared `BigInt`. The two
//! forms never overlap, which keeps equality and ordering a plain comparison.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;
use std::rc::Rc;

use bigdecimal::{BigDecimal, Signed, ToPrimitive};
use num_bigint::{BigInt, Sign};

#[derive(Clone)]
pub struct Int(Repr);

#[derive(Clone)]
enum Repr {
    Small(i64),
    /// Always outside the `i64` range.
    Big(Rc<BigInt>),
}

impl Int {
    /// The value as an `i64`, when it fits one.
    #[inline]
    pub fn small(&self) -> Option<i64> {
        match self.0 {
            Repr::Small(n) => Some(n),
            Repr::Big(_) => None,
        }
    }

    /// The value as a `BigInt`, borrowed when it already is one.
    pub fn big(&self) -> Cow<'_, BigInt> {
        match &self.0 {
            Repr::Small(n) => Cow::Owned(BigInt::from(*n)),
            Repr::Big(b) => Cow::Borrowed(b),
        }
    }

    pub fn to_bigint(&self) -> BigInt {
        self.big().into_owned()
    }

    pub fn is_zero(&self) -> bool {
        matches!(self.0, Repr::Small(0))
    }

    pub fn is_negative(&self) -> bool {
        match &self.0 {
            Repr::Small(n) => *n < 0,
            Repr::Big(b) => b.is_negative(),
        }
    }

    pub fn is_odd(&self) -> bool {
        match &self.0 {
            Repr::Small(n) => n & 1 == 1,
            Repr::Big(b) => b.bit(0),
        }
    }

    /// Bits in the magnitude, as [`BigInt::bits`] counts them.
    pub fn bits(&self) -> u64 {
        match &self.0 {
            Repr::Small(n) => u64::from(u64::BITS.saturating_sub(n.unsigned_abs().leading_zeros())),
            Repr::Big(b) => b.bits(),
        }
    }

    pub fn abs(&self) -> Int {
        match &self.0 {
            Repr::Small(n) => Int::from(i128::from(*n).abs()),
            Repr::Big(b) => Int::from(b.abs()),
        }
    }

    pub fn to_decimal(&self) -> BigDecimal {
        match &self.0 {
            Repr::Small(n) => BigDecimal::from(*n),
            Repr::Big(b) => BigDecimal::from(BigInt::clone(b)),
        }
    }
}

impl From<i64> for Int {
    #[inline]
    fn from(n: i64) -> Int {
        Int(Repr::Small(n))
    }
}

impl From<i128> for Int {
    #[inline]
    fn from(n: i128) -> Int {
        match i64::try_from(n) {
            Ok(small) => Int(Repr::Small(small)),
            Err(_) => Int(Repr::Big(Rc::new(BigInt::from(n)))),
        }
    }
}

impl From<u128> for Int {
    fn from(n: u128) -> Int {
        match i64::try_from(n) {
            Ok(small) => Int(Repr::Small(small)),
            Err(_) => Int(Repr::Big(Rc::new(BigInt::from(n)))),
        }
    }
}

macro_rules! from_machine_int {
    ($($t:ty),*) => {$(
        impl From<$t> for Int {
            #[inline]
            fn from(n: $t) -> Int {
                Int::from(i128::from(n))
            }
        }
    )*};
}

from_machine_int!(i8, i16, i32, u8, u16, u32, u64);

impl From<usize> for Int {
    fn from(n: usize) -> Int {
        Int::from(n as u128)
    }
}

impl From<isize> for Int {
    fn from(n: isize) -> Int {
        Int::from(n as i128)
    }
}

impl From<BigInt> for Int {
    fn from(n: BigInt) -> Int {
        match n.to_i64() {
            Some(small) => Int(Repr::Small(small)),
            None => Int(Repr::Big(Rc::new(n))),
        }
    }
}

impl From<&BigInt> for Int {
    fn from(n: &BigInt) -> Int {
        match n.to_i64() {
            Some(small) => Int(Repr::Small(small)),
            None => Int(Repr::Big(Rc::new(n.clone()))),
        }
    }
}

impl ToPrimitive for Int {
    fn to_i64(&self) -> Option<i64> {
        self.small()
    }

    fn to_u64(&self) -> Option<u64> {
        match &self.0 {
            Repr::Small(n) => u64::try_from(*n).ok(),
            Repr::Big(b) => b.to_u64(),
        }
    }

    fn to_i128(&self) -> Option<i128> {
        match &self.0 {
            Repr::Small(n) => Some(i128::from(*n)),
            Repr::Big(b) => b.to_i128(),
        }
    }

    fn to_u128(&self) -> Option<u128> {
        match &self.0 {
            Repr::Small(n) => u128::try_from(*n).ok(),
            Repr::Big(b) => b.to_u128(),
        }
    }

    /// Rounded to the nearest Float; infinity past the largest one.
    fn to_f64(&self) -> Option<f64> {
        match &self.0 {
            Repr::Small(n) => Some(*n as f64),
            Repr::Big(b) => b.to_f64(),
        }
    }
}

impl PartialEq for Int {
    fn eq(&self, other: &Int) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Int {}

/// The two forms never overlap, so equal values always share a form and a hash.
impl std::hash::Hash for Int {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match &self.0 {
            Repr::Small(n) => n.hash(state),
            Repr::Big(b) => b.hash(state),
        }
    }
}

impl PartialOrd for Int {
    fn partial_cmp(&self, other: &Int) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Int {
    fn cmp(&self, other: &Int) -> Ordering {
        match (&self.0, &other.0) {
            (Repr::Small(x), Repr::Small(y)) => x.cmp(y),
            (Repr::Big(x), Repr::Big(y)) => x.cmp(y),
            (Repr::Big(x), Repr::Small(_)) => sign_order(x),
            (Repr::Small(_), Repr::Big(y)) => sign_order(y).reverse(),
        }
    }
}

/// A big value against any small one: it lies past the whole `i64` range.
fn sign_order(big: &BigInt) -> Ordering {
    if big.sign() == Sign::Minus {
        Ordering::Less
    } else {
        Ordering::Greater
    }
}

impl fmt::Display for Int {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Small(n) => write!(f, "{n}"),
            Repr::Big(b) => write!(f, "{b}"),
        }
    }
}

impl fmt::Debug for Int {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_in_the_i64_range_are_small_and_others_big() {
        assert_eq!(Int::from(i64::MAX).small(), Some(i64::MAX));
        assert_eq!(Int::from(i64::MIN).small(), Some(i64::MIN));
        assert_eq!(Int::from(i128::from(i64::MAX) + 1).small(), None);
        assert_eq!(Int::from(BigInt::from(7)).small(), Some(7));
        assert_eq!(Int::from(u64::MAX).small(), None);
        assert_eq!(Int::from(i64::MIN).abs().to_string(), "9223372036854775808");
    }

    #[test]
    fn ordering_spans_both_forms() {
        let big = Int::from(BigInt::from(1) << 80u32);
        let neg_big = Int::from(-(BigInt::from(1) << 80u32));
        let small = Int::from(5);
        assert!(neg_big < small && small < big);
        assert!(Int::from(i64::MIN) > neg_big);
        assert_eq!(big, Int::from(BigInt::from(1) << 80u32));
        assert_ne!(big, small);
    }

    #[test]
    fn bits_match_bigint() {
        for n in [0i64, 1, -1, 2, 255, -256, i64::MAX, i64::MIN] {
            assert_eq!(Int::from(n).bits(), BigInt::from(n).bits(), "{n}");
        }
    }
}
