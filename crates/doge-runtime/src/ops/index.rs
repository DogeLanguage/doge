use std::cell::RefCell;
use std::num::NonZeroI128;

use num_traits::ToPrimitive;

use super::try_vec_with_capacity;
use crate::display::brief_int;
use crate::error::{DogeError, DogeResult};
use crate::methods::no_such_key;
use crate::ordered_map::{KeySet, OrderedMap};
use crate::value::{Int, Key, Range, RangeIter, Str, Value};

/// Negative indices count from the end (`-1` is the last); `None` past either
/// end. An Int too large for a machine index is out of bounds for any real
/// container.
fn position(i: &Int, len: usize) -> Option<usize> {
    let i = i.to_i128()?;
    let at = if i < 0 {
        i.checked_add(i128::try_from(len).ok()?)?
    } else {
        i
    };
    usize::try_from(at).ok().filter(|&at| at < len)
}

fn out_of_bounds(i: &Int, len: usize) -> DogeError {
    DogeError::index_out_of_bounds(format!(
        "index {} is out of bounds for length {len}",
        brief_int(i)
    ))
}

/// The values `[]`, slicing, `for`, and `in` look inside. Every other variant
/// is listed by name in [`collection`], so a new `Value` variant must decide
/// there whether it is one, and each operation's match then covers it.
pub(super) enum Collection<'a> {
    List(&'a RefCell<Vec<Value>>),
    Dict(&'a RefCell<OrderedMap>),
    Set(&'a RefCell<KeySet>),
    Range(&'a Range),
    Str(&'a Str),
    Bytes(&'a [u8]),
}

pub(super) fn collection(v: &Value) -> Option<Collection<'_>> {
    match v {
        Value::List(items) => Some(Collection::List(items)),
        Value::Dict(entries) => Some(Collection::Dict(entries)),
        Value::Set(elements) => Some(Collection::Set(elements)),
        Value::Range(range) => Some(Collection::Range(range)),
        Value::Str(s) => Some(Collection::Str(s)),
        Value::Bytes(b) => Some(Collection::Bytes(b)),
        Value::Int(_)
        | Value::Float(_)
        | Value::Decimal(_)
        | Value::Bool(_)
        | Value::None
        | Value::Object(_)
        | Value::Function(_)
        | Value::Class(_)
        | Value::BoundMethod(_)
        | Value::Socket(_)
        | Value::Pup(_)
        | Value::Bowl(_) => None,
    }
}

/// A Str indexes by character, never by byte: `"héllo"[1] == "é"`.
pub fn index_get(container: &Value, index: &Value) -> DogeResult {
    let Some(collection) = collection(container) else {
        return Err(DogeError::type_error(format!(
            "cannot index {}",
            container.describe()
        )));
    };
    match (collection, index) {
        (Collection::List(items), Value::Int(i)) => {
            let items = items.borrow();
            position(i, items.len())
                .and_then(|at| items.get(at))
                .cloned()
                .ok_or_else(|| out_of_bounds(i, items.len()))
        }
        (Collection::Str(s), Value::Int(i)) => position(i, s.char_len())
            .and_then(|at| s.char_at(at))
            .map(Value::Str)
            .ok_or_else(|| out_of_bounds(i, s.char_len())),
        (Collection::Bytes(b), Value::Int(i)) => position(i, b.len())
            .and_then(|at| b.get(at))
            .map(|&byte| Value::int(byte))
            .ok_or_else(|| out_of_bounds(i, b.len())),
        (Collection::Range(range), Value::Int(i)) => {
            let len = range_len(range);
            position(i, len)
                .and_then(|at| range.get(at as u128))
                .ok_or_else(|| out_of_bounds(i, len))
        }
        (Collection::Dict(d), key) => {
            let key = Key::of(key)?;
            let found = d.borrow().get(&key).cloned();
            found.ok_or_else(|| no_such_key(&key))
        }
        (
            Collection::List(_) | Collection::Str(_) | Collection::Bytes(_) | Collection::Range(_),
            _,
        ) => Err(DogeError::type_error(format!(
            "cannot index {} with {} (need an Int)",
            container.describe(),
            index.describe()
        ))),
        (Collection::Set(_), _) => Err(unindexable_set()),
    }
}

/// A Range longer than any machine index (past `usize` on a 32-bit target)
/// reads as the longest one: such positions are unreachable either way.
fn range_len(range: &Range) -> usize {
    usize::try_from(range.len()).unwrap_or(usize::MAX)
}

/// A Set has no positions, so `[]` and slicing have nothing to read.
fn unindexable_set() -> DogeError {
    DogeError::type_error("cannot index a Set (its elements have no positions)")
        .with_hint("test membership with x in s, or loop over it with for")
}

/// Str is immutable, so assigning into one is a catchable `TypeError`.
pub fn index_set(container: &Value, index: &Value, value: Value) -> DogeResult<()> {
    let Some(collection) = collection(container) else {
        return Err(DogeError::type_error(format!(
            "cannot index into {}",
            container.describe()
        )));
    };
    match (collection, index) {
        (Collection::List(items), Value::Int(i)) => {
            let mut items = items.borrow_mut();
            let len = items.len();
            let slot = position(i, len)
                .and_then(|at| items.get_mut(at))
                .ok_or_else(|| out_of_bounds(i, len))?;
            *slot = value;
            Ok(())
        }
        (Collection::Dict(d), key) => {
            d.borrow_mut().insert(Key::of(key)?, value);
            Ok(())
        }
        (Collection::Str(_), _) => Err(DogeError::type_error(
            "cannot assign into a Str (Str values are immutable)",
        )),
        (Collection::Bytes(_), _) => Err(DogeError::type_error(
            "cannot assign into a Bytes (Bytes values are immutable)",
        )),
        (Collection::Range(_), _) => Err(DogeError::type_error(
            "cannot assign into a Range (a Range is immutable)",
        )
        .with_hint("make a List first: list(r)")),
        (Collection::List(_), _) => Err(DogeError::type_error(format!(
            "cannot index a List with {} (need an Int)",
            index.describe()
        ))),
        (Collection::Set(_), _) => Err(DogeError::type_error(
            "cannot assign into a Set (its elements have no positions)",
        )
        .with_hint("add an element with s.add(x)")),
    }
}

/// An omitted slice bound arrives as `Value::None`. Out-of-range Ints saturate,
/// because slice bounds clamp rather than error.
fn slice_bound(what: &str, v: &Value) -> DogeResult<Option<i128>> {
    match v {
        Value::None => Ok(None),
        Value::Int(n) => Ok(Some(saturating_i128(n))),
        _ => Err(DogeError::type_error(format!(
            "a slice {what} must be an Int, not {}",
            v.describe()
        ))),
    }
}

/// Any bound past the `i64` range lies past every real length either way.
fn saturating_i128(n: &Int) -> i128 {
    n.to_i64().map_or(
        if n.is_negative() {
            i128::from(i64::MIN)
        } else {
            i128::from(i64::MAX)
        },
        i128::from,
    )
}

fn slice_step(v: &Value) -> DogeResult<NonZeroI128> {
    let step = match v {
        Value::None => 1,
        Value::Int(n) => saturating_i128(n),
        _ => {
            return Err(DogeError::type_error(format!(
                "a slice step must be an Int, not {}",
                v.describe()
            )))
        }
    };
    NonZeroI128::new(step).ok_or_else(|| DogeError::value_error("a slice step cannot be zero"))
}

/// The positions a slice picks: `count` of them, from `first` by `step`.
/// Bounds are clamped in `i128`, so no bound or step can overflow.
struct Picks {
    first: usize,
    step: NonZeroI128,
    count: usize,
}

impl Picks {
    /// Out-of-range bounds clamp, negative bounds count from the end, and a
    /// negative step walks backward.
    fn new(start: Option<i128>, end: Option<i128>, step: NonZeroI128, len: usize) -> Picks {
        let backward = step.is_negative();
        let len = i128::try_from(len).unwrap_or(i128::MAX);
        let (lower, upper) = if backward {
            (-1, len.saturating_sub(1))
        } else {
            (0, len)
        };
        let clamp = |bound: i128| {
            let bound = if bound < 0 {
                bound.saturating_add(len)
            } else {
                bound
            };
            bound.clamp(lower, upper)
        };
        let first = start.map_or(if backward { upper } else { lower }, clamp);
        let last = end.map_or(if backward { lower } else { upper }, clamp);
        let span = if backward {
            first.saturating_sub(last)
        } else {
            last.saturating_sub(first)
        };
        let count = match u128::try_from(span) {
            Ok(span) if span > 0 => {
                (span.saturating_sub(1) / step.unsigned_abs()).saturating_add(1)
            }
            _ => 0,
        };
        Picks {
            first: usize::try_from(first).unwrap_or(0),
            step,
            count: usize::try_from(count).unwrap_or(0),
        }
    }

    /// The picked items of a walk over all `len` items of a collection.
    fn pick<I, B>(&self, items: I, len: usize) -> B
    where
        I: DoubleEndedIterator,
        B: FromIterator<I::Item>,
    {
        let stride = usize::try_from(self.step.unsigned_abs().get()).unwrap_or(usize::MAX);
        if self.step.is_negative() {
            let from_end = len.saturating_sub(self.first).saturating_sub(1);
            items
                .rev()
                .skip(from_end)
                .step_by(stride)
                .take(self.count)
                .collect()
        } else {
            items
                .skip(self.first)
                .step_by(stride)
                .take(self.count)
                .collect()
        }
    }
}

/// Slices a List, Str (by character), Bytes, or Range into a new value of the
/// same type. Bounds clamp rather than erroring.
pub fn slice_get(container: &Value, start: &Value, end: &Value, step: &Value) -> DogeResult {
    let step = slice_step(step)?;
    let start = slice_bound("start", start)?;
    let end = slice_bound("end", end)?;
    match collection(container) {
        Some(Collection::List(items)) => {
            let items = items.borrow();
            let picks = Picks::new(start, end, step, items.len());
            Ok(Value::list(picks.pick(items.iter().cloned(), items.len())))
        }
        Some(Collection::Str(s)) => Ok(Value::str(slice_str(
            s,
            &Picks::new(start, end, step, s.char_len()),
        ))),
        Some(Collection::Bytes(b)) => {
            let picks = Picks::new(start, end, step, b.len());
            Ok(Value::bytes(
                picks.pick::<_, Vec<u8>>(b.iter().copied(), b.len()),
            ))
        }
        Some(Collection::Range(range)) => {
            let picks = Picks::new(start, end, step, range_len(range));
            Ok(Value::range(range.pick(
                picks.first as u128,
                picks.step.get(),
                picks.count as u128,
            )))
        }
        Some(Collection::Set(_)) => Err(unindexable_set()),
        Some(Collection::Dict(_)) | None => Err(DogeError::type_error(format!(
            "cannot slice {}",
            container.describe()
        ))),
    }
}

/// Only the characters between the first and last pick are walked: their byte
/// bounds come from [`Str::byte_offset`], so a slice costs its own span.
fn slice_str(s: &Str, picks: &Picks) -> String {
    if picks.count == 0 {
        return String::new();
    }
    let stride = usize::try_from(picks.step.unsigned_abs().get()).unwrap_or(usize::MAX);
    let reach = picks.count.saturating_sub(1).saturating_mul(stride);
    let (low, high) = if picks.step.is_negative() {
        (
            picks.first.saturating_sub(reach),
            picks.first.saturating_add(1),
        )
    } else {
        (
            picks.first,
            picks.first.saturating_add(reach).saturating_add(1),
        )
    };
    let window = s
        .byte_offset(low)
        .zip(s.byte_offset(high))
        .and_then(|(begin, finish)| s.get(begin..finish))
        .unwrap_or_default();
    if picks.step.get() == 1 {
        return window.to_owned();
    }
    let local = Picks {
        first: picks.first.saturating_sub(low),
        step: picks.step,
        count: picks.count,
    };
    local.pick(window.chars(), high.saturating_sub(low))
}

/// What a `for` loop walks: a snapshot of a collection's items, taken when the
/// loop starts so that mutating the value inside the body does not change what
/// the loop visits, or a Range's Ints made one at a time.
#[derive(Debug)]
pub enum Walk {
    Items(std::vec::IntoIter<Value>),
    Range(RangeIter),
}

impl Walk {
    /// How many values are left.
    fn remaining(&self) -> u128 {
        match self {
            Walk::Items(items) => items.len() as u128,
            Walk::Range(range) => range.remaining(),
        }
    }

    /// Every value left, in a `Vec`; a Range too long to hold is a catchable
    /// `Overflow`, checked before any Int is made. `label` names the caller.
    pub(crate) fn collect_all(self, label: &str) -> DogeResult<Vec<Value>> {
        match self {
            Walk::Items(items) => Ok(items.collect()),
            Walk::Range(range) => {
                let len = range.remaining();
                let mut items = try_vec_with_capacity(usize::try_from(len).unwrap_or(usize::MAX), || {
                    format!("{label} would need all {len} Ints of this range at once, more than fits in memory")
                })
                .map_err(|err| err.with_hint("loop over the range with for instead"))?;
                items.extend(range);
                Ok(items)
            }
        }
    }
}

impl Iterator for Walk {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        match self {
            Walk::Items(items) => items.next(),
            Walk::Range(range) => range.next(),
        }
    }
}

/// Walks `v` as a `for` loop does. A Dict yields its keys. A List no other value
/// shares (a fresh literal) hands over its items without a copy.
pub fn iter_value(v: Value) -> DogeResult<Walk> {
    walk(v).map_err(|other| DogeError::type_error(format!("cannot loop over {}", other.describe())))
}

/// [`iter_value`] for a builtin or method that takes anything a `for` loop walks;
/// `label` names it in the error.
pub(crate) fn walk_arg(label: &str, v: Value) -> DogeResult<Walk> {
    walk(v).map_err(|other| {
        crate::args::needs(
            label,
            "a List, Str, Dict, Set, Range, or Bytes to loop over",
            &other,
        )
    })
}

/// [`walk_arg`], every value collected into a `Vec`.
pub(crate) fn iter_arg(label: &str, v: Value) -> DogeResult<Vec<Value>> {
    walk_arg(label, v)?.collect_all(label)
}

/// The values a `for` loop visits, or the value back when it is not iterable.
fn walk(v: Value) -> Result<Walk, Value> {
    let items = match v {
        Value::Range(range) => return Ok(Walk::Range(range.iter())),
        Value::List(mut items) => match items.get_mut() {
            Some(own) => std::mem::take(own),
            None => items.borrow().clone(),
        },
        Value::Str(s) if s.is_ascii() => s
            .bytes()
            .map(|b| Value::Str(Str::from(char::from(b))))
            .collect(),
        Value::Str(s) => s.chars().map(|c| Value::Str(Str::from(c))).collect(),
        Value::Bytes(b) => b.iter().map(|&x| Value::int(x)).collect(),
        Value::Dict(entries) => entries.borrow().keys().map(Key::to_value).collect(),
        Value::Set(elements) => elements.borrow().keys().map(Key::to_value).collect(),
        other => return Err(other),
    };
    Ok(Walk::Items(Vec::into_iter(items)))
}

/// Walks `v` like a `for` loop. Returns exactly `fixed` values, plus one more when
/// `rest` is set: the List of every surplus value. A length that cannot fill the
/// targets is a catchable error.
pub fn unpack_value(v: Value, fixed: usize, rest: bool) -> DogeResult<Vec<Value>> {
    if collection(&v).is_none() {
        return Err(DogeError::type_error(format!(
            "cannot unpack {}",
            v.describe()
        )));
    }
    let walk = iter_value(v)?;
    let got = walk.remaining();
    let wanted = fixed as u128;
    if rest && got < wanted {
        return Err(DogeError::value_error(format!(
            "expected at least {fixed} values to unpack, but got {got}"
        )));
    }
    if !rest && got != wanted {
        return Err(DogeError::value_error(format!(
            "expected {fixed} values to unpack, but got {got}"
        )));
    }
    let mut values = walk.collect_all("unpacking")?;
    if rest {
        let collected = values.split_off(fixed);
        values.push(Value::list(collected));
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sliced(text: &str, start: Option<i64>, end: Option<i64>, step: i64) -> String {
        let bound = |b: Option<i64>| b.map_or(Value::None, Value::int);
        let got = slice_get(
            &Value::str(text),
            &bound(start),
            &bound(end),
            &Value::int(step),
        );
        got.unwrap().to_string()
    }

    #[test]
    fn str_slices_agree_for_ascii_and_other_text() {
        let cases = [
            (Some(1), Some(4), 1),
            (None, None, -1),
            (Some(-2), None, 1),
            (None, None, 2),
            (Some(4), Some(0), -2),
            (Some(10), None, -3),
            (Some(0), Some(0), 1),
        ];
        for (start, end, step) in cases {
            let ascii = sliced("abcdef", start, end, step);
            let accented = sliced("ábcdéf", start, end, step);
            let unaccent = |s: &str| s.replace('á', "a").replace('é', "e");
            assert_eq!(unaccent(&accented), ascii, "{start:?}:{end:?}:{step}");
        }
        assert_eq!(sliced("héllo", Some(1), Some(3), 1), "él");
    }

    #[test]
    fn huge_steps_and_bounds_never_overflow() {
        let max = Some(i64::MAX);
        assert_eq!(sliced("abc", Some(1), None, i64::MAX), "b");
        assert_eq!(sliced("abc", None, None, i64::MIN), "c");
        assert_eq!(sliced("abc", Some(i64::MIN), max, i64::MAX), "a");
        assert_eq!(sliced("abc", max, Some(i64::MIN), i64::MIN), "c");
        let huge = Value::int(num_bigint::BigInt::from(10).pow(30));
        let xs = Value::list(vec![Value::int(1), Value::int(2)]);
        let got = slice_get(&xs, &Value::None, &Value::None, &huge).unwrap();
        assert_eq!(got.to_string(), "[1]");
    }

    #[test]
    fn a_fresh_list_is_iterated_without_a_copy_and_a_shared_one_is_snapshotted() {
        let shared = Value::list(vec![Value::int(1)]);
        let items = iter_value(shared.clone()).unwrap();
        assert_eq!(items.count(), 1);
        assert_eq!(shared.to_string(), "[1]");
        assert_eq!(
            iter_value(Value::list(vec![Value::int(2)]))
                .unwrap()
                .count(),
            1
        );
    }
}
