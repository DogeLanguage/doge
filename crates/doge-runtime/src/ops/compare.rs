use std::cmp::Ordering;
use std::rc::Rc;

use bigdecimal::{FromPrimitive, ToPrimitive};
use num_bigint::BigInt;

use super::index::{collection, Collection};
use super::is_numeric;
use crate::error::{DogeError, DogeResult, ErrorKind};
use crate::value::{Int, Value};

/// How deep `==`, `in`, and sorting follow Lists and Dicts inside each other. A
/// List or Dict that contains itself reaches it, so comparing one is a
/// catchable `RecursionLimit` instead of a crash.
pub(crate) const NESTING_LIMIT: usize = 1000;

/// `doing` names the operation: `"compare"`, `"sort"`.
#[cold]
pub(crate) fn nested_too_deep(doing: &str) -> DogeError {
    DogeError::new(
        ErrorKind::RecursionLimit,
        format!(
            "cannot {doing} values nested more than {NESTING_LIMIT} deep (a List or Dict that contains itself nests forever)"
        ),
    )
}

/// Only for pairing a `Float` with a `Decimal`. `None` for a non-number or NaN.
fn numeric_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Int(n) => n.to_f64(),
        Value::Float(f) => Some(*f),
        Value::Decimal(d) => d.to_f64(),
        _ => None,
    }
}

/// Exact except for a Decimal against a Float, which goes through `f64`. `None`
/// when a NaN is involved. Both operands must be numeric.
fn numeric_cmp(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        (Value::Decimal(x), Value::Decimal(y)) => Some(x.cmp(y)),
        (Value::Int(x), Value::Decimal(y)) => Some(x.to_decimal().cmp(y)),
        (Value::Decimal(x), Value::Int(y)) => Some((**x).cmp(&y.to_decimal())),
        (Value::Int(x), Value::Float(y)) => int_float_cmp(x, *y),
        (Value::Float(x), Value::Int(y)) => int_float_cmp(y, *x).map(Ordering::reverse),
        _ => numeric_f64(a)?.partial_cmp(&numeric_f64(b)?),
    }
}

/// The least `i64`, exactly a Float: every whole Float in `I64_FLOOR..-I64_FLOOR`
/// converts to an `i64` exactly.
const I64_FLOOR: f64 = i64::MIN as f64;

/// An Int against a Float without rounding the Int to `f64`, which would make
/// `2 ** 53 + 1` equal `2.0 ** 53` and so break transitivity. A finite Float's
/// floor is a whole number and converts to an Int exactly.
fn int_float_cmp(x: &Int, f: f64) -> Option<Ordering> {
    if f.is_nan() {
        return None;
    }
    if f.is_infinite() {
        return Some(if f > 0.0 {
            Ordering::Less
        } else {
            Ordering::Greater
        });
    }
    let floor = f.floor();
    let whole = if (I64_FLOOR..-I64_FLOOR).contains(&floor) {
        Int::from(floor as i64)
    } else {
        Int::from(BigInt::from_f64(floor)?)
    };
    Some(match x.cmp(&whole) {
        Ordering::Equal if f > floor => Ordering::Less,
        other => other,
    })
}

/// `None` unless both are numbers, so the caller falls through to structural
/// comparison. Compares by value: `dec("0.10") == dec("0.1")` and `1 == 1.0`.
fn numeric_equal(a: &Value, b: &Value) -> Option<bool> {
    if is_numeric(a) && is_numeric(b) {
        Some(numeric_cmp(a, b) == Some(Ordering::Equal))
    } else {
        None
    }
}

/// Numbers compare across types and Lists/Dicts deeply; any other cross-type
/// pair is unequal. Lists or Dicts nested past [`NESTING_LIMIT`] (as one that
/// contains itself is) are a catchable `RecursionLimit`.
pub fn try_values_equal(a: &Value, b: &Value) -> DogeResult<bool> {
    equal_at(a, b, 0)
}

/// [`try_values_equal`] for tests, where the values nest shallowly.
#[cfg(test)]
pub(crate) fn values_equal(a: &Value, b: &Value) -> bool {
    matches!(try_values_equal(a, b), Ok(true))
}

fn equal_at(a: &Value, b: &Value, depth: usize) -> DogeResult<bool> {
    if let Some(numeric) = numeric_equal(a, b) {
        return Ok(numeric);
    }
    match (a, b) {
        (Value::List(x), Value::List(y)) => {
            let (xb, yb) = (x.borrow(), y.borrow());
            if xb.len() != yb.len() {
                return Ok(false);
            }
            let depth = deeper(depth)?;
            for (p, q) in xb.iter().zip(yb.iter()) {
                if !equal_at(p, q, depth)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (Value::Dict(x), Value::Dict(y)) => {
            let (xb, yb) = (x.borrow(), y.borrow());
            if xb.len() != yb.len() {
                return Ok(false);
            }
            let depth = deeper(depth)?;
            for (k, v) in xb.iter() {
                match yb.get(k) {
                    Some(w) if equal_at(v, w, depth)? => {}
                    _ => return Ok(false),
                }
            }
            Ok(true)
        }
        (Value::BoundMethod(x), Value::BoundMethod(y)) => {
            Ok(x.method == y.method && same_instance(&x.receiver, &y.receiver, depth)?)
        }
        _ => Ok(scalar_equal(a, b)),
    }
}

fn deeper(depth: usize) -> DogeResult<usize> {
    if depth >= NESTING_LIMIT {
        Err(nested_too_deep("compare"))
    } else {
        Ok(depth + 1)
    }
}

/// Every pair [`equal_at`] does not descend into.
fn scalar_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Bytes(x), Value::Bytes(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::None, Value::None) => true,
        (Value::Object(x), Value::Object(y)) => Rc::ptr_eq(x, y),
        (Value::Function(x), Value::Function(y)) => {
            x.fn_id == y.fn_id
                && x.captures.len() == y.captures.len()
                && x.captures
                    .iter()
                    .zip(y.captures.iter())
                    .all(|(p, q)| Rc::ptr_eq(p, q))
        }
        (Value::Class(x), Value::Class(y)) => x.fn_id == y.fn_id,
        (Value::Error(x), Value::Error(y)) => {
            x.kind == y.kind && x.message == y.message && x.file == y.file && x.line == y.line
        }
        (Value::Socket(x), Value::Socket(y)) => Rc::ptr_eq(x, y),
        (Value::Pup(x), Value::Pup(y)) => Rc::ptr_eq(x, y),
        (Value::Bowl(x), Value::Bowl(y)) => Rc::ptr_eq(x, y),
        // Explicit variants make a new same-type equality case mandatory.
        (Value::Int(_), _)
        | (Value::Float(_), _)
        | (Value::Decimal(_), _)
        | (Value::Str(_), _)
        | (Value::Bytes(_), _)
        | (Value::Bool(_), _)
        | (Value::None, _)
        | (Value::List(_), _)
        | (Value::Dict(_), _)
        | (Value::Object(_), _)
        | (Value::Function(_), _)
        | (Value::Class(_), _)
        | (Value::BoundMethod(_), _)
        | (Value::Error(_), _)
        | (Value::Socket(_), _)
        | (Value::Pup(_), _)
        | (Value::Bowl(_), _) => false,
    }
}

/// A List or Dict receiver compares by identity too, so `xs.append` on two
/// equal but distinct lists names two different bound methods.
fn same_instance(a: &Value, b: &Value, depth: usize) -> DogeResult<bool> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => Ok(Rc::ptr_eq(x, y)),
        (Value::List(x), Value::List(y)) => Ok(Rc::ptr_eq(x, y)),
        (Value::Dict(x), Value::Dict(y)) => Ok(Rc::ptr_eq(x, y)),
        _ => equal_at(a, b, depth),
    }
}

pub fn eq(a: &Value, b: &Value) -> DogeResult {
    try_values_equal(a, b).map(Value::Bool)
}

pub fn ne(a: &Value, b: &Value) -> DogeResult {
    try_values_equal(a, b).map(|equal| Value::Bool(!equal))
}

/// The position of the first element equal to `target`. Shared by `in`,
/// `List.contains`, `List.index_of`, and `List.remove` so their rule is identical.
pub(crate) fn position_of(items: &[Value], target: &Value) -> DogeResult<Option<usize>> {
    for (at, element) in items.iter().enumerate() {
        if try_values_equal(element, target)? {
            return Ok(Some(at));
        }
    }
    Ok(None)
}

/// A List tests elements, a Dict keys, a Str substrings, Bytes a byte or a
/// sub-slice. Any other container is a catchable `TypeError`.
pub fn in_(needle: &Value, container: &Value) -> DogeResult {
    contains(needle, container).map(Value::Bool)
}

pub fn not_in(needle: &Value, container: &Value) -> DogeResult {
    contains(needle, container).map(|found| Value::Bool(!found))
}

fn contains(needle: &Value, container: &Value) -> DogeResult<bool> {
    let found = match collection(container) {
        Some(Collection::List(items)) => position_of(&items.borrow(), needle)?.is_some(),
        // A non-Str cannot be a Dict key, so it is absent rather than an error.
        Some(Collection::Dict(entries)) => match needle {
            Value::Str(k) => entries.borrow().contains_key(k),
            _ => false,
        },
        Some(Collection::Str(haystack)) => match needle {
            Value::Str(sub) => haystack.contains(sub.as_str()),
            _ => {
                return Err(DogeError::type_error(format!(
                    "can only check if a Str is in a Str, not {}",
                    needle.describe()
                )));
            }
        },
        Some(Collection::Bytes(haystack)) => match needle {
            Value::Int(n) => n.to_u8().is_some_and(|b| haystack.contains(&b)),
            Value::Bytes(sub) => {
                sub.is_empty() || haystack.windows(sub.len()).any(|w| w == &sub[..])
            }
            _ => {
                return Err(DogeError::type_error(format!(
                    "can only check if an Int or Bytes is in a Bytes, not {}",
                    needle.describe()
                )));
            }
        },
        None => {
            return Err(DogeError::type_error(format!(
                "in wants a List, Dict, Str, or Bytes on the right, not {}",
                container.describe()
            )));
        }
    };
    Ok(found)
}

/// Numbers compare across types; Str and Bytes compare lexicographically;
/// anything else is a `TypeError`. `None` when a NaN is involved, as IEEE 754
/// gives a NaN no order. `List.sort` and `nerd.min`/`nerd.max` reuse this so
/// they match `<`.
pub(crate) fn order(a: &Value, b: &Value) -> DogeResult<Option<Ordering>> {
    if is_numeric(a) && is_numeric(b) {
        return Ok(numeric_cmp(a, b));
    }
    if let (Value::Str(x), Value::Str(y)) = (a, b) {
        return Ok(Some(x.cmp(y)));
    }
    if let (Value::Bytes(x), Value::Bytes(y)) = (a, b) {
        return Ok(Some(x.as_ref().cmp(y.as_ref())));
    }
    Err(DogeError::type_error(format!(
        "cannot compare {} and {}",
        a.describe(),
        b.describe()
    )))
}

pub fn lt(a: &Value, b: &Value) -> DogeResult {
    Ok(Value::Bool(order(a, b)? == Some(Ordering::Less)))
}

pub fn le(a: &Value, b: &Value) -> DogeResult {
    Ok(Value::Bool(matches!(
        order(a, b)?,
        Some(Ordering::Less | Ordering::Equal)
    )))
}

pub fn gt(a: &Value, b: &Value) -> DogeResult {
    Ok(Value::Bool(order(a, b)? == Some(Ordering::Greater)))
}

pub fn ge(a: &Value, b: &Value) -> DogeResult {
    Ok(Value::Bool(matches!(
        order(a, b)?,
        Some(Ordering::Greater | Ordering::Equal)
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_membership_subslice_and_ordering() {
        let hay = Value::bytes([104, 105, 33]);
        assert!(matches!(
            in_(&Value::int(105), &hay.clone()).unwrap(),
            Value::Bool(true)
        ));
        assert!(matches!(
            in_(&Value::int(200), &hay.clone()).unwrap(),
            Value::Bool(false)
        ));
        assert!(matches!(
            in_(&Value::int(999), &hay.clone()).unwrap(),
            Value::Bool(false)
        ));
        assert!(matches!(
            in_(&Value::bytes([105, 33]), &hay.clone()).unwrap(),
            Value::Bool(true)
        ));
        assert!(matches!(
            in_(&Value::bytes([104, 33]), &hay.clone()).unwrap(),
            Value::Bool(false)
        ));
        assert_eq!(
            order(&Value::bytes([1, 2]), &Value::bytes([1, 3])).unwrap(),
            Some(Ordering::Less)
        );
    }

    #[test]
    fn int_float_comparison_is_exact_past_f64_precision() {
        let two_53 = BigInt::from(1u64 << 53);
        let above = Value::int(&two_53 + 1);
        let float = Value::Float(9_007_199_254_740_992.0);
        assert_eq!(order(&above, &float).unwrap(), Some(Ordering::Greater));
        assert_eq!(order(&float, &above).unwrap(), Some(Ordering::Less));
        assert!(!values_equal(&above, &float));
        assert!(values_equal(&Value::int(two_53), &float));
        assert!(values_equal(&Value::int(1), &Value::Float(1.0)));
        assert_eq!(
            order(&Value::int(1), &Value::Float(1.5)).unwrap(),
            Some(Ordering::Less)
        );
        assert_eq!(
            order(&Value::int(-2), &Value::Float(-1.5)).unwrap(),
            Some(Ordering::Less)
        );
        assert_eq!(
            order(&Value::int(-1), &Value::Float(-1.5)).unwrap(),
            Some(Ordering::Greater)
        );
        assert_eq!(
            order(&Value::int(i64::MAX), &Value::Float(f64::INFINITY)).unwrap(),
            Some(Ordering::Less)
        );
        assert_eq!(
            order(&Value::int(i64::MIN), &Value::Float(f64::NEG_INFINITY)).unwrap(),
            Some(Ordering::Greater)
        );
        assert_eq!(
            order(&Value::int(0), &Value::Float(f64::NAN)).unwrap(),
            None
        );
    }

    #[test]
    fn every_ordering_comparison_with_a_nan_is_false() {
        let nan = || Value::Float(f64::NAN);
        let others = [
            nan(),
            Value::int(1),
            Value::Float(2.5),
            Value::Float(f64::INFINITY),
            Value::Float(f64::NEG_INFINITY),
            Value::decimal("1.5".parse().unwrap()),
        ];
        for other in others {
            for (x, y) in [(nan(), other.clone()), (other.clone(), nan())] {
                for op in [lt, le, gt, ge] {
                    assert!(matches!(
                        op(&x.clone(), &y.clone()).unwrap(),
                        Value::Bool(false)
                    ));
                }
            }
        }
        let err = lt(&nan(), &Value::str("x")).unwrap_err();
        assert_eq!(err.message, "cannot compare a Float and a Str");
    }

    #[test]
    fn bound_methods_equal_only_on_the_same_receiver_and_name() {
        let a = Value::object(0, "Shibe");
        let b = Value::object(0, "Shibe");
        assert!(values_equal(
            &Value::bound_method(a.clone(), "speak"),
            &Value::bound_method(a.clone(), "speak"),
        ));
        assert!(!values_equal(
            &Value::bound_method(a.clone(), "speak"),
            &Value::bound_method(a.clone(), "wag"),
        ));
        assert!(!values_equal(
            &Value::bound_method(a, "speak"),
            &Value::bound_method(b, "speak"),
        ));
    }

    #[test]
    fn collection_bound_methods_compare_receivers_by_identity_not_contents() {
        let xs = Value::list(vec![Value::int(1)]);
        let twin = Value::list(vec![Value::int(1)]);
        assert!(values_equal(&xs, &twin));
        assert!(values_equal(
            &Value::bound_method(xs.clone(), "append"),
            &Value::bound_method(xs.clone(), "append"),
        ));
        assert!(!values_equal(
            &Value::bound_method(xs, "append"),
            &Value::bound_method(twin, "append"),
        ));
        let d = Value::dict(crate::ordered_map::OrderedMap::new());
        let other = Value::dict(crate::ordered_map::OrderedMap::new());
        assert!(values_equal(
            &Value::bound_method(d.clone(), "keys"),
            &Value::bound_method(d.clone(), "keys"),
        ));
        assert!(!values_equal(
            &Value::bound_method(d, "keys"),
            &Value::bound_method(other, "keys"),
        ));
    }
}
