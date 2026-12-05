//! The generator is `xoshiro256**` seeded through `SplitMix64`, both public
//! domain. State is thread-local and lazily seeded from the OS random source (the
//! clock if that fails), so each pup gets its own stream; `roll.seed` reseeds only
//! the calling thread. Fast and statistically sound, but predictable: secrets
//! come from `crypto.token`.

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use num_bigint::{BigInt, BigUint};

use crate::args::{int_arg, needs};
use crate::display::brief_int;
use crate::error::{DogeError, DogeResult};
use crate::value::{Int, Value};

/// Turns 53 random bits into a uniform Float without ever reaching `1.0`.
const FLOAT_DIVISOR: f64 = (1u64 << 53) as f64;

/// Bumped once per clock-fallback seed so two threads seeding in the same clock
/// tick still get distinct streams.
static SEED_COUNTER: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static RNG: RefCell<Xoshiro256ss> = RefCell::new(Xoshiro256ss::from_entropy());
}

/// Expands one seed into four well-mixed words, so even a seed of `0` produces a
/// healthy `xoshiro256**` state.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

struct Xoshiro256ss {
    s: [u64; 4],
}

impl Xoshiro256ss {
    fn from_seed(seed: u64) -> Self {
        let mut sm = SplitMix64(seed);
        Xoshiro256ss {
            s: [sm.next(), sm.next(), sm.next(), sm.next()],
        }
    }

    /// The whole 256-bit state straight from the OS. An all-zero state would
    /// stay zero forever, so that (or no OS source) falls back to the clock.
    fn from_entropy() -> Self {
        let mut bytes = [0u8; 32];
        if getrandom::getrandom(&mut bytes).is_ok() && bytes.iter().any(|&b| b != 0) {
            let mut words = bytes.chunks_exact(8).map(|chunk| {
                chunk
                    .iter()
                    .rev()
                    .fold(0u64, |word, &byte| (word << 8) | u64::from(byte))
            });
            return Xoshiro256ss {
                s: std::array::from_fn(|_| words.next().unwrap_or_default()),
            };
        }
        Xoshiro256ss::from_clock()
    }

    fn from_clock() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let count = SEED_COUNTER.fetch_add(1, Ordering::Relaxed);
        Xoshiro256ss::from_seed(nanos ^ count.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Lemire's method: rejects the low zone that would skew the mapping, so there
    /// is no modulo bias.
    fn below(&mut self, bound: NonZeroU64) -> u64 {
        let wide = u128::from(bound.get());
        let mut x = self.next_u64();
        let mut m = (x as u128).wrapping_mul(wide);
        let mut low = m as u64;
        if low < bound.get() {
            let threshold = bound.get().wrapping_neg() % bound;
            while low < threshold {
                x = self.next_u64();
                m = (x as u128).wrapping_mul(wide);
                low = m as u64;
            }
        }
        (m >> 64) as u64
    }

    fn next_float(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / FLOAT_DIVISOR
    }

    /// Uniform in `0..=max`: Lemire's method when the range fits a word,
    /// otherwise rejection sampling over just enough random bits, which accepts
    /// more than half of the draws.
    fn up_to_big(&mut self, max: &BigUint) -> BigUint {
        let small_bound = u64::try_from(max)
            .ok()
            .and_then(|max| max.checked_add(1))
            .and_then(NonZeroU64::new);
        if let Some(bound) = small_bound {
            return BigUint::from(self.below(bound));
        }
        let bits = max.bits();
        let words = bits.div_ceil(64) as usize;
        let unused_top_bits = bits.wrapping_neg() % 64;
        loop {
            let mut draws: Vec<u64> = (0..words).map(|_| self.next_u64()).collect();
            if let Some(top) = draws.last_mut() {
                *top &= u64::MAX >> unused_top_bits;
            }
            let digits = draws
                .iter()
                .flat_map(|&draw| [draw as u32, (draw >> 32) as u32])
                .collect();
            let candidate = BigUint::new(digits);
            if candidate <= *max {
                return candidate;
            }
        }
    }
}

/// An Int of any size, unlike the machine-sized readers in `args`.
fn whole<'a>(label: &str, v: &'a Value) -> DogeResult<&'a Int> {
    match v {
        Value::Int(n) => Ok(n),
        _ => Err(needs(label, "an Int", v)),
    }
}

fn with_rng<T>(f: impl FnOnce(&mut Xoshiro256ss) -> T) -> T {
    RNG.with(|rng| f(&mut rng.borrow_mut()))
}

fn list_arg<'a>(fname: &str, v: &'a Value) -> DogeResult<&'a Rc<RefCell<Vec<Value>>>> {
    match v {
        Value::List(items) => Ok(items),
        _ => Err(needs(format_args!("roll.{fname}"), "a List", v)),
    }
}

pub fn roll_seed(n: &Value) -> DogeResult {
    let seed = int_arg("roll.seed", n)?;
    with_rng(|rng| *rng = Xoshiro256ss::from_seed(seed as u64));
    Ok(Value::None)
}

/// Inclusive of `high`; the bounds may be Ints of any size. `low` above `high` is
/// a catchable `ValueError`.
pub fn roll_int(low: &Value, high: &Value) -> DogeResult {
    let low = whole("roll.int", low)?;
    let high = whole("roll.int", high)?;
    if low > high {
        let (low, high) = (brief_int(low), brief_int(high));
        let hint = if format!("{low}{high}").contains('…') {
            "swap the bounds, so the smaller one comes first".to_string()
        } else {
            format!("swap the bounds: roll.int({high}, {low})")
        };
        return Err(DogeError::value_error(format!(
            "roll.int needs low <= high, but {low} > {high}"
        ))
        .with_hint(hint));
    }
    let low = low.big();
    let max = (high.big().as_ref() - low.as_ref()).magnitude().clone();
    let draw = with_rng(|rng| rng.up_to_big(&max));
    Ok(Value::int(low.as_ref() + BigInt::from(draw)))
}

pub fn roll_float() -> DogeResult {
    Ok(Value::Float(with_rng(|rng| rng.next_float())))
}

/// An empty List is a catchable `ValueError`.
pub fn roll_choice(list: &Value) -> DogeResult {
    let items = list_arg("choice", list)?.borrow();
    NonZeroU64::new(items.len() as u64)
        .and_then(|bound| items.get(with_rng(|rng| rng.below(bound)) as usize))
        .cloned()
        .ok_or_else(|| {
            DogeError::value_error(
                "roll.choice needs a non-empty List: there is nothing to choose from",
            )
        })
}

/// Returns a new List: module functions are pure, only list methods mutate in
/// place.
pub fn roll_shuffle(list: &Value) -> DogeResult {
    let mut items: Vec<Value> = list_arg("shuffle", list)?.borrow().clone();
    let len = items.len();
    with_rng(|rng| fisher_yates(rng, &mut items, len));
    Ok(Value::list(items))
}

/// Distinct by position, so duplicate values may appear if the List holds them.
/// `k` below zero or above the length is a catchable `ValueError`.
pub fn roll_sample(list: &Value, k: &Value) -> DogeResult {
    let items: Vec<Value> = list_arg("sample", list)?.borrow().clone();
    let k = int_arg("roll.sample", k)?;
    if k < 0 || k as u128 > items.len() as u128 {
        return Err(DogeError::value_error(format!(
            "roll.sample needs 0 <= k <= {}, got {k}",
            items.len()
        )));
    }
    let mut items = items;
    let k = k as usize;
    with_rng(|rng| fisher_yates(rng, &mut items, k));
    items.truncate(k);
    Ok(Value::list(items))
}

/// Partial Fisher-Yates over the first `count` positions; with
/// `count == items.len()` it is a full shuffle.
fn fisher_yates(rng: &mut Xoshiro256ss, items: &mut [Value], count: usize) {
    let mut rest = items;
    for _ in 0..count {
        let Some(bound) = NonZeroU64::new(rest.len() as u64) else {
            break;
        };
        rest.swap(0, rng.below(bound) as usize);
        let Some((_, tail)) = std::mem::take(&mut rest).split_first_mut() else {
            break;
        };
        rest = tail;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use bigdecimal::ToPrimitive;

    fn seed(n: i64) {
        roll_seed(&Value::int(n)).unwrap();
    }

    fn as_int(v: Value) -> i64 {
        match v {
            Value::Int(n) => n.to_i64().unwrap(),
            other => panic!("expected an Int, got {other:?}"),
        }
    }

    fn as_list(v: Value) -> Vec<Value> {
        match v {
            Value::List(items) => items.borrow().clone(),
            other => panic!("expected a List, got {other:?}"),
        }
    }

    #[test]
    fn same_seed_reproduces_the_sequence() {
        seed(1234);
        let first: Vec<i64> = (0..10)
            .map(|_| as_int(roll_int(&Value::int(0), &Value::int(1_000_000)).unwrap()))
            .collect();
        seed(1234);
        let second: Vec<i64> = (0..10)
            .map(|_| as_int(roll_int(&Value::int(0), &Value::int(1_000_000)).unwrap()))
            .collect();
        assert_eq!(first, second);
    }

    #[test]
    fn int_stays_within_the_inclusive_range() {
        seed(7);
        for _ in 0..1000 {
            let n = as_int(roll_int(&Value::int(-3), &Value::int(3)).unwrap());
            assert!((-3..=3).contains(&n), "{n} out of range");
        }
    }

    #[test]
    fn int_with_equal_bounds_is_that_bound() {
        seed(7);
        assert_eq!(as_int(roll_int(&Value::int(5), &Value::int(5)).unwrap()), 5);
    }

    #[test]
    fn int_takes_bounds_of_any_size() {
        let huge = BigInt::from(10).pow(40);
        seed(3);
        for _ in 0..200 {
            let n = match roll_int(&Value::int(-huge.clone()), &Value::int(huge.clone())).unwrap() {
                Value::Int(n) => n.to_bigint(),
                other => panic!("expected an Int, got {other:?}"),
            };
            assert!(-huge.clone() <= n && n <= huge, "{n}");
        }
        let near = &huge + 1u32;
        let picks: Vec<String> = (0..64)
            .map(|_| {
                roll_int(&Value::int(huge.clone()), &Value::int(near.clone()))
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert!(picks.contains(&huge.to_string()) && picks.contains(&near.to_string()));
    }

    #[test]
    fn a_full_i64_span_draws_one_word_as_before() {
        seed(9);
        let first = roll_int(&Value::int(i64::MIN), &Value::int(i64::MAX)).unwrap();
        seed(9);
        let word = with_rng(|rng| rng.next_u64()) as i64;
        assert_eq!(
            first.to_string(),
            (BigInt::from(i64::MIN) + BigInt::from(word as u64)).to_string()
        );
    }

    #[test]
    fn up_to_big_is_uniform_enough_over_a_two_word_bound() {
        let bound = BigUint::from(3u32) << 64u32;
        let mut rng = Xoshiro256ss::from_seed(1);
        let mut thirds = [0u32; 3];
        for _ in 0..3000 {
            let draw = rng.up_to_big(&(&bound - 1u32));
            assert!(draw < bound);
            let third = (draw >> 64u32)
                .to_u64_digits()
                .first()
                .copied()
                .unwrap_or(0);
            thirds[third as usize] += 1;
        }
        assert!(
            thirds.iter().all(|&n| (800..1200).contains(&n)),
            "{thirds:?}"
        );
    }

    #[test]
    fn entropy_seeding_gives_distinct_streams() {
        let mut a = Xoshiro256ss::from_entropy();
        let mut b = Xoshiro256ss::from_entropy();
        assert_ne!(a.next_u64(), b.next_u64());
    }

    #[test]
    fn int_low_above_high_is_value_error() {
        assert_eq!(
            roll_int(&Value::int(5), &Value::int(1)).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn float_stays_in_the_unit_interval() {
        seed(99);
        for _ in 0..1000 {
            let f = match roll_float().unwrap() {
                Value::Float(f) => f,
                other => panic!("expected a Float, got {other:?}"),
            };
            assert!((0.0..1.0).contains(&f), "{f} out of range");
        }
    }

    #[test]
    fn choice_returns_a_member_and_rejects_empty() {
        seed(42);
        let list = Value::list(vec![Value::int(10), Value::int(20), Value::int(30)]);
        for _ in 0..100 {
            let n = as_int(roll_choice(&list).unwrap());
            assert!([10, 20, 30].contains(&n));
        }
        assert_eq!(
            roll_choice(&Value::list(vec![])).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn shuffle_is_a_permutation_that_leaves_the_input_untouched() {
        seed(2024);
        let list = Value::list((0..8).map(Value::int).collect());
        let shuffled = as_list(roll_shuffle(&list).unwrap());
        let after: Vec<i64> = as_list(list).into_iter().map(as_int).collect();
        assert_eq!(after, (0..8).collect::<Vec<_>>());
        let mut got: Vec<i64> = shuffled.into_iter().map(as_int).collect();
        got.sort_unstable();
        assert_eq!(got, (0..8).collect::<Vec<_>>());
    }

    #[test]
    fn sample_draws_k_distinct_positions() {
        seed(2024);
        let list = Value::list((0..10).map(Value::int).collect());
        let picked = as_list(roll_sample(&list, &Value::int(4)).unwrap());
        assert_eq!(picked.len(), 4);
        let mut values: Vec<i64> = picked.into_iter().map(as_int).collect();
        values.sort_unstable();
        values.dedup();
        assert_eq!(values.len(), 4, "sampled positions should be distinct");
    }

    #[test]
    fn sample_bounds_are_value_errors() {
        let list = Value::list((0..3).map(Value::int).collect());
        assert_eq!(
            roll_sample(&list, &Value::int(4)).unwrap_err().kind,
            ErrorKind::ValueError
        );
        assert_eq!(
            roll_sample(&list, &Value::int(-1)).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn sample_of_zero_is_empty_and_of_all_is_a_permutation() {
        seed(1);
        let list = Value::list((0..5).map(Value::int).collect());
        assert!(as_list(roll_sample(&list, &Value::int(0)).unwrap()).is_empty());
        let all = as_list(roll_sample(&list, &Value::int(5)).unwrap());
        let mut values: Vec<i64> = all.into_iter().map(as_int).collect();
        values.sort_unstable();
        assert_eq!(values, (0..5).collect::<Vec<_>>());
    }

    #[test]
    fn wrong_arg_types_are_type_errors() {
        assert_eq!(
            roll_seed(&Value::str("x")).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            roll_int(&Value::str("x"), &Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            roll_choice(&Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            roll_shuffle(&Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            roll_sample(&Value::int(1), &Value::int(1))
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
    }
}
