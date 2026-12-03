use std::cell::RefCell;

use bigdecimal::ToPrimitive;

use crate::display::brief_int;
use crate::error::{DogeError, DogeResult};
use crate::ordered_map::OrderedMap;
use crate::value::{Int, Str, Value};

/// Negative indices count from the end (`-1` is the last). An Int too large for a
/// machine index is out of bounds for any real container, so it is the same
/// catchable error, never a panic.
fn normalize_index(i: &Int, len: usize) -> DogeResult<usize> {
    let at = i.to_i128().map(|i| if i < 0 { i + len as i128 } else { i });
    match at
        .and_then(|at| usize::try_from(at).ok())
        .filter(|&at| at < len)
    {
        Some(at) => Ok(at),
        None => Err(DogeError::index_out_of_bounds(format!(
            "index {} is out of bounds for length {len}",
            brief_int(i)
        ))),
    }
}

/// The values `[]`, slicing, `for`, and `in` look inside. Every other variant
/// is listed by name in [`collection`], so a new `Value` variant must decide
/// there whether it is one, and each operation's match then covers it.
pub(super) enum Collection<'a> {
    List(&'a RefCell<Vec<Value>>),
    Dict(&'a RefCell<OrderedMap>),
    Str(&'a Str),
    Bytes(&'a [u8]),
}

pub(super) fn collection(v: &Value) -> Option<Collection<'_>> {
    match v {
        Value::List(items) => Some(Collection::List(items)),
        Value::Dict(entries) => Some(Collection::Dict(entries)),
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
        | Value::Error(_)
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
            let idx = normalize_index(i, items.len())?;
            Ok(items[idx].clone())
        }
        (Collection::Str(s), Value::Int(i)) => {
            let idx = normalize_index(i, s.char_len())?;
            Ok(Value::Str(s.char_at(idx)))
        }
        (Collection::Bytes(b), Value::Int(i)) => {
            let idx = normalize_index(i, b.len())?;
            Ok(Value::int(b[idx]))
        }
        (Collection::Dict(d), Value::Str(k)) => d
            .borrow()
            .get(k)
            .cloned()
            .ok_or_else(|| DogeError::key_error(format!("no such key: {k:?}"))),
        (Collection::List(_) | Collection::Str(_) | Collection::Bytes(_), _) => {
            Err(DogeError::type_error(format!(
                "cannot index {} with {} (need an Int)",
                container.describe(),
                index.describe()
            )))
        }
        (Collection::Dict(_), _) => Err(DogeError::type_error(format!(
            "cannot index a Dict with {} (keys are Str)",
            index.describe()
        ))),
    }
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
            let idx = normalize_index(i, items.len())?;
            items[idx] = value;
            Ok(())
        }
        (Collection::Dict(d), Value::Str(k)) => {
            d.borrow_mut().insert(k, value);
            Ok(())
        }
        (Collection::Str(_), _) => Err(DogeError::type_error(
            "cannot assign into a Str (Str values are immutable)",
        )),
        (Collection::Bytes(_), _) => Err(DogeError::type_error(
            "cannot assign into a Bytes (Bytes values are immutable)",
        )),
        (Collection::List(_), _) => Err(DogeError::type_error(format!(
            "cannot index a List with {} (need an Int)",
            index.describe()
        ))),
        (Collection::Dict(_), _) => Err(DogeError::type_error(format!(
            "cannot index a Dict with {} (keys are Str)",
            index.describe()
        ))),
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

fn slice_step(v: &Value) -> DogeResult<i128> {
    match v {
        Value::None => Ok(1),
        Value::Int(n) if n.is_zero() => Err(DogeError::value_error("a slice step cannot be zero")),
        Value::Int(n) => Ok(saturating_i128(n)),
        _ => Err(DogeError::type_error(format!(
            "a slice step must be an Int, not {}",
            v.describe()
        ))),
    }
}

/// The positions a slice picks: `count` of them, from `first` by `step`.
/// Computed in `i128`, so no bound or step can overflow.
struct Picks {
    first: i128,
    step: i128,
    count: usize,
}

impl Picks {
    /// Out-of-range bounds clamp, negative bounds count from the end, and a
    /// negative step walks backward.
    fn new(start: Option<i128>, end: Option<i128>, step: i128, len: usize) -> Picks {
        let len = len as i128;
        let (lower, upper) = if step < 0 { (-1, len - 1) } else { (0, len) };
        let clamp = |bound: i128| {
            let bound = if bound < 0 { bound + len } else { bound };
            bound.clamp(lower, upper)
        };
        let first = start.map_or(if step < 0 { upper } else { lower }, clamp);
        let last = end.map_or(if step < 0 { lower } else { upper }, clamp);
        let span = if step < 0 { first - last } else { last - first };
        let count = if span > 0 {
            (span - 1) / step.abs() + 1
        } else {
            0
        };
        Picks {
            first,
            step,
            count: usize::try_from(count).unwrap_or(0),
        }
    }

    fn positions(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.count).map(|k| (self.first + k as i128 * self.step) as usize)
    }

    /// The step as a stride, for a contiguous walk in its direction.
    fn stride(&self) -> usize {
        usize::try_from(self.step.unsigned_abs()).unwrap_or(usize::MAX)
    }
}

/// Slices a List, Str (by character), or Bytes into a new value of the same
/// type. Bounds clamp rather than erroring.
pub fn slice_get(container: &Value, start: &Value, end: &Value, step: &Value) -> DogeResult {
    let step = slice_step(step)?;
    let start = slice_bound("start", start)?;
    let end = slice_bound("end", end)?;
    match collection(container) {
        Some(Collection::List(items)) => {
            let items = items.borrow();
            let picks = Picks::new(start, end, step, items.len());
            Ok(Value::list(
                picks.positions().map(|i| items[i].clone()).collect(),
            ))
        }
        Some(Collection::Str(s)) => Ok(Value::str(slice_str(
            s,
            &Picks::new(start, end, step, s.char_len()),
        ))),
        Some(Collection::Bytes(b)) => {
            let picks = Picks::new(start, end, step, b.len());
            Ok(Value::bytes(
                picks.positions().map(|i| b[i]).collect::<Vec<u8>>(),
            ))
        }
        Some(Collection::Dict(_)) | None => Err(DogeError::type_error(format!(
            "cannot slice {}",
            container.describe()
        ))),
    }
}

/// ASCII text slices by byte; other text walks its characters once, from the
/// nearer end of the slice, without collecting them.
fn slice_str(s: &Str, picks: &Picks) -> String {
    if picks.count == 0 {
        return String::new();
    }
    let first = picks.first as usize;
    if s.is_ascii() && picks.step == 1 {
        return s[first..first + picks.count].to_string();
    }
    if s.is_ascii() {
        let bytes = s.as_bytes();
        return picks.positions().map(|i| char::from(bytes[i])).collect();
    }
    if picks.step == 1 {
        let mut offsets = s.char_indices().map(|(at, _)| at).skip(first);
        let begin = offsets.next().unwrap_or(s.len());
        let finish = offsets.nth(picks.count - 1).unwrap_or(s.len());
        return s[begin..finish].to_string();
    }
    if picks.step > 0 {
        s.chars()
            .skip(first)
            .step_by(picks.stride())
            .take(picks.count)
            .collect()
    } else {
        let from_end = s.char_len() - 1 - first;
        s.chars()
            .rev()
            .skip(from_end)
            .step_by(picks.stride())
            .take(picks.count)
            .collect()
    }
}

/// A snapshot taken when the loop starts, so mutating the value inside the body
/// does not change what the loop visits. A Dict yields its keys. A List no other
/// value shares (a fresh `range`, a literal) hands over its items without a copy.
pub fn iter_value(v: Value) -> DogeResult<Vec<Value>> {
    match v {
        Value::List(mut items) => Ok(match items.get_mut() {
            Some(own) => std::mem::take(own),
            None => items.borrow().clone(),
        }),
        Value::Str(s) if s.is_ascii() => Ok(s
            .bytes()
            .map(|b| Value::Str(Str::from(char::from(b))))
            .collect()),
        Value::Str(s) => Ok(s.chars().map(|c| Value::Str(Str::from(c))).collect()),
        Value::Bytes(b) => Ok(b.iter().map(|&x| Value::int(x)).collect()),
        Value::Dict(entries) => Ok(entries
            .borrow()
            .iter()
            .map(|(k, _)| Value::Str(k.clone()))
            .collect()),
        other => Err(DogeError::type_error(format!(
            "cannot loop over {}",
            other.describe()
        ))),
    }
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
    let mut values = iter_value(v)?;
    if rest {
        if values.len() < fixed {
            return Err(DogeError::value_error(format!(
                "expected at least {fixed} values to unpack, but got {}",
                values.len()
            )));
        }
        let collected = values.split_off(fixed);
        values.push(Value::list(collected));
    } else if values.len() != fixed {
        return Err(DogeError::value_error(format!(
            "expected {fixed} values to unpack, but got {}",
            values.len()
        )));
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
        assert_eq!(items.len(), 1);
        assert_eq!(shared.to_string(), "[1]");
        assert_eq!(
            iter_value(Value::list(vec![Value::int(2)])).unwrap().len(),
            1
        );
    }
}
