//! `range(start, stop, step)`: a lazy sequence of Ints, made on demand. The
//! bounds a user writes fit `i64`; a slice of a Range may compute a `stop` or a
//! `step` past that, but every element stays inside the bounds it came from.
//! Working in `i128` keeps every step of the arithmetic exact.

use std::fmt;

use super::{Int, Value};

/// `step` is never zero. Two Ranges are equal when they make the same Ints.
#[derive(Debug, Clone, Copy)]
pub struct Range {
    start: i128,
    stop: i128,
    step: i128,
}

impl Range {
    /// `None` for a zero step.
    pub fn new(start: i64, stop: i64, step: i64) -> Option<Range> {
        (step != 0).then_some(Range {
            start: i128::from(start),
            stop: i128::from(stop),
            step: i128::from(step),
        })
    }

    /// How many Ints it makes. At most `2^64`, so it always fits.
    pub fn len(&self) -> u128 {
        let span = if self.step > 0 {
            self.stop.saturating_sub(self.start)
        } else {
            self.start.saturating_sub(self.stop)
        };
        match u128::try_from(span) {
            Ok(span) if span > 0 => span
                .saturating_sub(1)
                .checked_div(self.step.unsigned_abs())
                .map_or(0, |steps| steps.saturating_add(1)),
            _ => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The Int at position `at`, counted from the start; `None` past the end.
    pub fn get(&self, at: u128) -> Option<Value> {
        (at < self.len()).then(|| self.nth(at))
    }

    fn nth(&self, at: u128) -> Value {
        let offset = i128::try_from(at).unwrap_or(i128::MAX);
        int_value(self.start.saturating_add(offset.saturating_mul(self.step)))
    }

    /// Constant time: no Int is made.
    pub fn contains(&self, n: i128) -> bool {
        let inside = if self.step > 0 {
            self.start <= n && n < self.stop
        } else {
            self.stop < n && n <= self.start
        };
        inside && n.saturating_sub(self.start).checked_rem(self.step) == Some(0)
    }

    /// The Range of `count` elements starting at position `first` and taking
    /// every `stride`-th one (backward when negative). With fewer than two
    /// elements the step is 1, which makes the same Ints whatever it was.
    pub(crate) fn pick(&self, first: u128, stride: i128, count: u128) -> Range {
        let begin = i128::try_from(first).unwrap_or(i128::MAX);
        let start = self.start.saturating_add(begin.saturating_mul(self.step));
        let step = if count >= 2 {
            self.step.saturating_mul(stride)
        } else {
            1
        };
        let count = i128::try_from(count).unwrap_or(i128::MAX);
        Range {
            start,
            stop: start.saturating_add(count.saturating_mul(step)),
            step,
        }
    }

    pub fn iter(&self) -> RangeIter {
        RangeIter {
            next: self.start,
            left: self.len(),
            step: self.step,
        }
    }

    /// Whether both make the same Ints, in the same order.
    pub fn same_as(&self, other: &Range) -> bool {
        let len = self.len();
        len == other.len()
            && (len == 0 || (self.start == other.start && (len == 1 || self.step == other.step)))
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.step == 1 {
            write!(f, "range({}, {})", self.start, self.stop)
        } else {
            write!(f, "range({}, {}, {})", self.start, self.stop, self.step)
        }
    }
}

/// Walks a [`Range`] one Int at a time.
#[derive(Debug, Clone)]
pub struct RangeIter {
    next: i128,
    left: u128,
    step: i128,
}

impl RangeIter {
    pub fn remaining(&self) -> u128 {
        self.left
    }
}

impl Iterator for RangeIter {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        if self.left == 0 {
            return None;
        }
        let current = self.next;
        self.left = self.left.saturating_sub(1);
        if self.left > 0 {
            self.next = self.next.saturating_add(self.step);
        }
        Some(int_value(current))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match usize::try_from(self.left) {
            Ok(left) => (left, Some(left)),
            Err(_) => (usize::MAX, None),
        }
    }
}

fn int_value(n: i128) -> Value {
    Value::Int(Int::from(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(range: &Range) -> Vec<String> {
        range.iter().map(|v| v.to_string()).collect()
    }

    fn range(start: i64, stop: i64, step: i64) -> Range {
        Range::new(start, stop, step).unwrap()
    }

    #[test]
    fn lengths_and_elements_follow_the_step() {
        assert_eq!(texts(&range(0, 10, 3)), ["0", "3", "6", "9"]);
        assert_eq!(texts(&range(5, 0, -2)), ["5", "3", "1"]);
        assert_eq!(range(0, 0, 1).len(), 0);
        assert_eq!(range(3, 0, 1).len(), 0);
        assert_eq!(range(i64::MIN, i64::MAX, 1).len(), u128::from(u64::MAX));
        assert!(Range::new(0, 1, 0).is_none());
    }

    #[test]
    fn the_last_element_near_the_i64_edge_does_not_overflow() {
        let edge = range(i64::MAX - 2, i64::MAX, 1);
        assert_eq!(
            texts(&edge),
            [(i64::MAX - 2).to_string(), (i64::MAX - 1).to_string()]
        );
        let down = range(i64::MIN + 2, i64::MIN, -1);
        assert_eq!(texts(&down).len(), 2);
    }

    #[test]
    fn membership_is_arithmetic() {
        let r = range(1, 10, 3);
        assert!(r.contains(7));
        assert!(!r.contains(8));
        assert!(!r.contains(10));
        let down = range(10, 0, -5);
        assert!(down.contains(5));
        assert!(!down.contains(0));
    }

    #[test]
    fn equality_compares_the_ints_made() {
        assert!(range(0, 0, 1).same_as(&range(5, 2, 3)));
        assert!(range(0, 3, 5).same_as(&range(0, 1, 1)));
        assert!(range(0, 10, 3).same_as(&range(0, 11, 3)));
        assert!(!range(0, 10, 3).same_as(&range(0, 10, 2)));
    }

    #[test]
    fn display_shows_the_step_only_when_it_is_not_one() {
        assert_eq!(range(0, 10, 1).to_string(), "range(0, 10)");
        assert_eq!(range(0, 10, 3).to_string(), "range(0, 10, 3)");
    }

    #[test]
    fn picking_makes_a_range_of_the_chosen_elements() {
        let r = range(0, 10, 1);
        assert_eq!(texts(&r.pick(1, 3, 3)), ["1", "4", "7"]);
        assert_eq!(texts(&r.pick(9, -2, 5)), ["9", "7", "5", "3", "1"]);
        assert_eq!(r.pick(4, 7, 1).to_string(), "range(4, 5)");
    }
}
