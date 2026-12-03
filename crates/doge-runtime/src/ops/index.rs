use std::cell::RefCell;

use bigdecimal::{ToPrimitive, Zero};
use num_bigint::BigInt;

use crate::display::brief_int;
use crate::error::{DogeError, DogeResult};
use crate::ordered_map::OrderedMap;
use crate::value::Value;

/// Negative indices count from the end (`-1` is the last).
fn normalize_index(i: i64, len: usize) -> DogeResult<usize> {
    let len_i = len as i64;
    let idx = if i < 0 { i + len_i } else { i };
    if idx < 0 || idx >= len_i {
        Err(DogeError::index_out_of_bounds(format!(
            "index {i} is out of bounds for length {len}"
        )))
    } else {
        Ok(idx as usize)
    }
}

/// An Int too large for a machine index is out of bounds for any real container,
/// so it is the same catchable error, never a panic.
fn normalize_bigindex(i: &BigInt, len: usize) -> DogeResult<usize> {
    match i.to_i64() {
        Some(v) => normalize_index(v, len),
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
    Str(&'a str),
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
            let idx = normalize_bigindex(i, items.len())?;
            Ok(items[idx].clone())
        }
        (Collection::Str(s), Value::Int(i)) => {
            let chars: Vec<char> = s.chars().collect();
            let idx = normalize_bigindex(i, chars.len())?;
            Ok(Value::str(chars[idx].to_string()))
        }
        (Collection::Bytes(b), Value::Int(i)) => {
            let idx = normalize_bigindex(i, b.len())?;
            Ok(Value::int(b[idx]))
        }
        (Collection::Dict(d), Value::Str(k)) => d
            .borrow()
            .get(k.as_ref())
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
            let idx = normalize_bigindex(i, items.len())?;
            items[idx] = value;
            Ok(())
        }
        (Collection::Dict(d), Value::Str(k)) => {
            d.borrow_mut().insert(k.to_string(), value);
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

/// An omitted slice bound arrives as `Value::None`.
fn slice_bound(what: &str, v: &Value) -> DogeResult<Option<i64>> {
    match v {
        Value::None => Ok(None),
        // Out-of-range Ints saturate because slice bounds clamp rather than error.
        Value::Int(n) => Ok(Some(bigint_to_bound(n))),
        _ => Err(DogeError::type_error(format!(
            "a slice {what} must be an Int, not {}",
            v.describe()
        ))),
    }
}

fn bigint_to_bound(n: &BigInt) -> i64 {
    n.to_i64()
        .unwrap_or(if n.sign() == num_bigint::Sign::Minus {
            i64::MIN
        } else {
            i64::MAX
        })
}

/// A step past the machine range saturates: it selects at most one element
/// either way.
fn slice_step(v: &Value) -> DogeResult<i64> {
    match v {
        Value::None => Ok(1),
        Value::Int(n) if n.is_zero() => Err(DogeError::value_error("a slice step cannot be zero")),
        Value::Int(n) => Ok(bigint_to_bound(n)),
        _ => Err(DogeError::type_error(format!(
            "a slice step must be an Int, not {}",
            v.describe()
        ))),
    }
}

/// Out-of-range bounds clamp, negative bounds count from the end, and a negative
/// step walks backward.
fn slice_indices(start: Option<i64>, end: Option<i64>, step: i64, len: usize) -> Vec<usize> {
    let len = len as i64;
    let (lower, upper) = if step < 0 { (-1, len - 1) } else { (0, len) };
    let clamp = |bound: i64| {
        let bound = if bound < 0 { bound + len } else { bound };
        bound.clamp(lower, upper)
    };
    let start = match start {
        Some(s) => clamp(s),
        None => {
            if step < 0 {
                upper
            } else {
                lower
            }
        }
    };
    let end = match end {
        Some(e) => clamp(e),
        None => {
            if step < 0 {
                lower
            } else {
                upper
            }
        }
    };

    let mut indices = Vec::new();
    let mut i = start;
    if step > 0 {
        while i < end {
            indices.push(i as usize);
            i += step;
        }
    } else {
        while i > end {
            indices.push(i as usize);
            i += step;
        }
    }
    indices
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
            let picked = slice_indices(start, end, step, items.len())
                .into_iter()
                .map(|i| items[i].clone())
                .collect();
            Ok(Value::list(picked))
        }
        Some(Collection::Str(s)) => {
            let chars: Vec<char> = s.chars().collect();
            let picked: String = slice_indices(start, end, step, chars.len())
                .into_iter()
                .map(|i| chars[i])
                .collect();
            Ok(Value::str(picked))
        }
        Some(Collection::Bytes(b)) => {
            let picked: Vec<u8> = slice_indices(start, end, step, b.len())
                .into_iter()
                .map(|i| b[i])
                .collect();
            Ok(Value::bytes(picked))
        }
        Some(Collection::Dict(_)) | None => Err(DogeError::type_error(format!(
            "cannot slice {}",
            container.describe()
        ))),
    }
}

/// A snapshot taken when the loop starts, so mutating the value inside the body
/// does not change what the loop visits. A Dict yields its keys.
pub fn iter_value(v: &Value) -> DogeResult<Vec<Value>> {
    match collection(v) {
        Some(Collection::List(items)) => Ok(items.borrow().clone()),
        Some(Collection::Str(s)) => Ok(s.chars().map(|c| Value::str(c.to_string())).collect()),
        Some(Collection::Bytes(b)) => Ok(b.iter().map(|&x| Value::int(x)).collect()),
        Some(Collection::Dict(entries)) => Ok(entries
            .borrow()
            .iter()
            .map(|(k, _)| Value::str(k))
            .collect()),
        None => Err(DogeError::type_error(format!(
            "cannot loop over {}",
            v.describe()
        ))),
    }
}

/// Walks `v` like a `for` loop. Returns exactly `fixed` values, plus one more when
/// `rest` is set: the List of every surplus value. A length that cannot fill the
/// targets is a catchable error.
pub fn unpack_value(v: &Value, fixed: usize, rest: bool) -> DogeResult<Vec<Value>> {
    let mut values = iter_value(v)
        .map_err(|_| DogeError::type_error(format!("cannot unpack {}", v.describe())))?;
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
