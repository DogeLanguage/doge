use std::cmp::Ordering;
use std::rc::Rc;

use num_bigint::BigInt;
use num_traits::{FromPrimitive, ToPrimitive};

use super::decimal::{round_to_scale, Rounding};
use super::index::{collection, Collection};
use super::is_numeric;
use crate::error::{DogeError, DogeResult, ErrorKind};
use crate::functions::Engine;
use crate::ordered_map::{KeySet, OrderedMap};
use crate::value::{Decimal, Int, Key, Shared, Value};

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

/// Exact for every pair, as no number is rounded to another type first. `None`
/// when a NaN is involved. Both operands must be numeric.
fn numeric_cmp(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        (Value::Decimal(x), Value::Decimal(y)) => Some(x.cmp(y)),
        (Value::Int(x), Value::Decimal(y)) => Some(Decimal::from(x).cmp(y)),
        (Value::Decimal(x), Value::Int(y)) => Some((**x).cmp(&Decimal::from(y))),
        (Value::Int(x), Value::Float(y)) => int_float_cmp(x, *y),
        (Value::Float(x), Value::Int(y)) => int_float_cmp(y, *x).map(Ordering::reverse),
        (Value::Decimal(x), Value::Float(y)) => decimal_float_cmp(x, *y),
        (Value::Float(x), Value::Decimal(y)) => decimal_float_cmp(y, *x).map(Ordering::reverse),
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y),
        _ => None,
    }
}

/// The least `i64`, exactly a Float: every whole Float in `I64_FLOOR..-I64_FLOOR`
/// converts to an `i64` exactly.
const I64_FLOOR: f64 = i64::MIN as f64;

/// An Int against a Float without rounding the Int to `f64`, which would make
/// `2 ** 53 + 1` equal `2.0 ** 53` and so break transitivity. A finite Float's
/// floor is a whole number and converts to an Int exactly.
fn int_float_cmp(x: &Int, f: f64) -> Option<Ordering> {
    if !f.is_finite() {
        return beside_non_finite(f);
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

/// A Decimal against a Float. A finite Float is a binary fraction, which a
/// Decimal holds exactly, so neither side is rounded: `dec("0.1") != 0.1`.
fn decimal_float_cmp(x: &Decimal, f: f64) -> Option<Ordering> {
    if !f.is_finite() {
        return beside_non_finite(f);
    }
    Some(x.cmp(&Decimal::exact_from_f64(f)?))
}

/// Where an Int or a Decimal, always finite, stands against a NaN (unordered)
/// or an infinity.
fn beside_non_finite(f: f64) -> Option<Ordering> {
    if f.is_nan() {
        None
    } else if f > 0.0 {
        Some(Ordering::Less)
    } else {
        Some(Ordering::Greater)
    }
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

/// Numbers compare across types and Lists/Dicts deeply, an object with an
/// `equals` hook through it; any other cross-type pair is unequal. Lists or
/// Dicts nested more than 1000 deep (as one that contains itself is) are a
/// catchable `RecursionLimit`. The walk keeps its own stack, so no depth can
/// overflow the native one.
pub fn try_values_equal(a: &Value, b: &Value, engine: &mut dyn Engine) -> DogeResult<bool> {
    let mut open = Vec::new();
    if !descend(a, b, &mut open, engine)? {
        return Ok(false);
    }
    while let Some(pair) = open.last_mut() {
        match pair.next_pair() {
            Next::Pair(p, q) => {
                if !descend(&p, &q, &mut open, engine)? {
                    return Ok(false);
                }
            }
            Next::Differs => return Ok(false),
            Next::Done => {
                open.pop();
            }
        }
    }
    Ok(true)
}

/// [`try_values_equal`] for tests, where the values nest shallowly and no class
/// has a hook.
#[cfg(test)]
pub(crate) fn values_equal(a: &Value, b: &Value) -> bool {
    matches!(
        try_values_equal(a, b, &mut crate::functions::NoProgram),
        Ok(true)
    )
}

/// Two Lists or Dicts of one size being compared, and how far along.
enum OpenPair {
    Lists(Shared<Vec<Value>>, Shared<Vec<Value>>, usize),
    Dicts(Shared<OrderedMap>, Shared<OrderedMap>, usize),
}

enum Next {
    Pair(Value, Value),
    /// A key of the left Dict is missing from the right one.
    Differs,
    Done,
}

impl OpenPair {
    fn next_pair(&mut self) -> Next {
        match self {
            OpenPair::Lists(x, y, at) => {
                let pair = x
                    .borrow()
                    .get(*at)
                    .cloned()
                    .zip(y.borrow().get(*at).cloned());
                *at = at.saturating_add(1);
                pair.map_or(Next::Done, |(p, q)| Next::Pair(p, q))
            }
            OpenPair::Dicts(x, y, slot) => {
                let x = x.borrow();
                let Some((found, key, value)) = x.next_entry(*slot) else {
                    return Next::Done;
                };
                *slot = found.saturating_add(1);
                match y.borrow().get(key) {
                    Some(other) => Next::Pair(value.clone(), other.clone()),
                    None => Next::Differs,
                }
            }
        }
    }
}

/// Compares `a` and `b` as far as one level goes: `Ok(false)` when they already
/// differ; for two Lists or Dicts of one size, opens them on `open` to compare
/// their contents next.
fn descend(
    a: &Value,
    b: &Value,
    open: &mut Vec<OpenPair>,
    engine: &mut dyn Engine,
) -> DogeResult<bool> {
    if let Some(numeric) = numeric_equal(a, b) {
        return Ok(numeric);
    }
    if matches!(a, Value::Object(_)) || matches!(b, Value::Object(_)) {
        if let Some(equal) = crate::hooks::hooked_equal(a, b, engine) {
            return equal;
        }
    }
    let pair = match (a, b) {
        (Value::List(x), Value::List(y)) if x.borrow().len() == y.borrow().len() => {
            OpenPair::Lists(x.clone(), y.clone(), 0)
        }
        (Value::Dict(x), Value::Dict(y)) if x.borrow().len() == y.borrow().len() => {
            OpenPair::Dicts(x.clone(), y.clone(), 0)
        }
        (Value::List(_), Value::List(_)) | (Value::Dict(_), Value::Dict(_)) => return Ok(false),
        (Value::Set(x), Value::Set(y)) => return Ok(same_elements(&x.borrow(), &y.borrow())),
        (Value::BoundMethod(x), Value::BoundMethod(y)) => {
            return Ok(x.method == y.method && same_instance(&x.receiver, &y.receiver));
        }
        _ => return Ok(scalar_equal(a, b)),
    };
    if open.len() >= NESTING_LIMIT {
        return Err(nested_too_deep("compare"));
    }
    open.push(pair);
    Ok(true)
}

/// Order does not matter: `{1, 2} == {2, 1}`.
fn same_elements(x: &KeySet, y: &KeySet) -> bool {
    x.len() == y.len() && x.keys().all(|key| y.contains_key(key))
}

/// Every pair [`descend`] does not open.
fn scalar_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Bytes(x), Value::Bytes(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::None, Value::None) => true,
        (Value::Range(x), Value::Range(y)) => x.same_as(y),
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
        | (Value::Set(_), _)
        | (Value::Range(_), _)
        | (Value::Object(_), _)
        | (Value::Function(_), _)
        | (Value::Class(_), _)
        | (Value::BoundMethod(_), _)
        | (Value::Socket(_), _)
        | (Value::Pup(_), _)
        | (Value::Bowl(_), _) => false,
    }
}

/// A receiver compares by identity, so `xs.append` on two equal but distinct
/// Lists names two different bound methods.
fn same_instance(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => Rc::ptr_eq(x, y),
        (Value::List(x), Value::List(y)) => Rc::ptr_eq(x, y),
        (Value::Dict(x), Value::Dict(y)) => Rc::ptr_eq(x, y),
        (Value::Set(x), Value::Set(y)) => Rc::ptr_eq(x, y),
        _ => scalar_equal(a, b),
    }
}

pub fn eq(a: &Value, b: &Value, engine: &mut dyn Engine) -> DogeResult {
    try_values_equal(a, b, engine).map(Value::Bool)
}

pub fn ne(a: &Value, b: &Value, engine: &mut dyn Engine) -> DogeResult {
    try_values_equal(a, b, engine).map(|equal| Value::Bool(!equal))
}

/// The position of the first element equal to `target`. Shared by `in`,
/// `List.contains`, `List.index_of`, and `List.remove` so their rule is identical.
/// `items` is a snapshot: an `equals` hook may change the List it came from.
pub(crate) fn position_of(
    items: &[Value],
    target: &Value,
    engine: &mut dyn Engine,
) -> DogeResult<Option<usize>> {
    position_from(items, target, 0, engine)
}

/// [`position_of`], looking only at `start` and after.
pub(crate) fn position_from(
    items: &[Value],
    target: &Value,
    start: usize,
    engine: &mut dyn Engine,
) -> DogeResult<Option<usize>> {
    for (at, element) in items.iter().enumerate().skip(start) {
        if try_values_equal(element, target, engine)? {
            return Ok(Some(at));
        }
    }
    Ok(None)
}

/// A List tests elements, a Dict keys, a Set elements, a Str substrings, Bytes a
/// byte or a sub-slice. Any other container is a catchable `TypeError`, and so is
/// a needle that cannot be a Dict key or Set element.
pub fn in_(needle: &Value, container: &Value, engine: &mut dyn Engine) -> DogeResult {
    contains(needle, container, engine).map(Value::Bool)
}

pub fn not_in(needle: &Value, container: &Value, engine: &mut dyn Engine) -> DogeResult {
    contains(needle, container, engine).map(|found| Value::Bool(!found))
}

fn contains(needle: &Value, container: &Value, engine: &mut dyn Engine) -> DogeResult<bool> {
    let found = match collection(container) {
        Some(Collection::List(items)) => {
            let snapshot = items.borrow().clone();
            position_of(&snapshot, needle, engine)?.is_some()
        }
        Some(Collection::Dict(entries)) => entries.borrow().contains_key(&Key::of(needle)?),
        Some(Collection::Set(elements)) => elements.borrow().contains_key(&Key::of(needle)?),
        Some(Collection::Range(range)) => whole_number(needle).is_some_and(|n| range.contains(n)),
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
                "in wants a List, Dict, Set, Range, Str, or Bytes on the right, not {}",
                container.describe()
            )));
        }
    };
    Ok(found)
}

/// The whole number `v` equals, for `in` on a Range: `2.0` and `dec("2")` are
/// in `range(3)` because each `== 2`.
fn whole_number(v: &Value) -> Option<i128> {
    match v {
        Value::Int(n) => n.to_i128(),
        Value::Float(f) if f.fract() == 0.0 => f.to_i128(),
        Value::Decimal(d) if d.is_integer() => {
            round_to_scale(d, 0, Rounding::Down).unscaled().to_i128()
        }
        _ => None,
    }
}

/// Numbers compare across types; Str and Bytes compare lexicographically; two
/// Lists compare as `sort` orders them; anything else is a `TypeError`. `None` when a NaN is involved, as IEEE 754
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
    if let (Value::List(_), Value::List(_)) = (a, b) {
        return crate::methods::list_order(a, b).map(Some);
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

    /// The comparisons with no program running: no class has a hook.
    fn eq(a: &Value, b: &Value) -> DogeResult {
        super::eq(a, b, &mut crate::functions::NoProgram)
    }

    fn ne(a: &Value, b: &Value) -> DogeResult {
        super::ne(a, b, &mut crate::functions::NoProgram)
    }

    fn in_(needle: &Value, container: &Value) -> DogeResult {
        super::in_(needle, container, &mut crate::functions::NoProgram)
    }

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
    fn decimal_float_comparison_is_exact() {
        let dec = |text: &str| Value::decimal(Decimal::parse(text).unwrap());
        let tenth = Value::Float(0.1);
        assert!(!values_equal(&dec("0.1"), &tenth));
        assert!(values_equal(
            &dec("0.1000000000000000055511151231257827021181583404541015625"),
            &tenth
        ));
        assert_eq!(order(&dec("0.1"), &tenth).unwrap(), Some(Ordering::Less));
        assert_eq!(order(&tenth, &dec("0.1")).unwrap(), Some(Ordering::Greater));
        let two_53 = Value::Float(9_007_199_254_740_992.0);
        assert!(!values_equal(&dec("9007199254740993"), &two_53));
        assert!(values_equal(&dec("9007199254740992.0"), &two_53));
        assert!(!values_equal(&dec("1e400"), &Value::Float(f64::INFINITY)));
        assert_eq!(
            order(&dec("1e400"), &Value::Float(f64::INFINITY)).unwrap(),
            Some(Ordering::Less)
        );
        assert_eq!(
            order(&dec("-1e400"), &Value::Float(f64::NEG_INFINITY)).unwrap(),
            Some(Ordering::Greater)
        );
        assert_eq!(
            order(&dec("1e-400"), &Value::Float(0.0)).unwrap(),
            Some(Ordering::Greater)
        );
        assert!(values_equal(&dec("0.00"), &Value::Float(-0.0)));
        assert_eq!(order(&dec("1"), &Value::Float(f64::NAN)).unwrap(), None);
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
            Value::decimal(Decimal::parse("1.5").unwrap()),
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
    fn comparing_a_value_that_contains_itself_is_a_recursion_limit() {
        let xs = crate::value::self_containing_list();
        let err = eq(&xs, &xs).unwrap_err();
        assert_eq!(err.kind, ErrorKind::RecursionLimit);
        assert_eq!(
            err.message,
            "cannot compare values nested more than 1000 deep (a List or Dict that contains itself nests forever)"
        );
        let holder = Value::list(vec![xs.clone()]);
        assert_eq!(
            in_(&xs, &holder).unwrap_err().kind,
            ErrorKind::RecursionLimit
        );
        assert!(matches!(in_(&Value::int(1), &xs), Ok(Value::Bool(true))));
        let other = crate::value::self_containing_list();
        assert_eq!(ne(&xs, &other).unwrap_err().kind, ErrorKind::RecursionLimit);
        let d = Value::dict(crate::ordered_map::OrderedMap::new());
        if let Value::Dict(entries) = &d {
            entries.borrow_mut().insert("me", d.clone());
        }
        assert_eq!(eq(&d, &d).unwrap_err().kind, ErrorKind::RecursionLimit);
    }

    #[test]
    fn nesting_up_to_the_limit_compares_and_past_it_raises() {
        let nested = |depth: usize| {
            let mut v = Value::int(0);
            for _ in 0..depth {
                v = Value::list(vec![v]);
            }
            v
        };
        let at_limit = nested(NESTING_LIMIT);
        assert!(matches!(
            eq(&at_limit, &nested(NESTING_LIMIT)),
            Ok(Value::Bool(true))
        ));
        let past = nested(NESTING_LIMIT + 1);
        assert_eq!(
            eq(&past, &nested(NESTING_LIMIT + 1)).unwrap_err().kind,
            ErrorKind::RecursionLimit
        );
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

    fn not_in(needle: &Value, container: &Value) -> DogeResult {
        super::not_in(needle, container, &mut crate::functions::NoProgram)
    }

    fn int(n: i64) -> Value {
        Value::int(n)
    }

    fn float(f: f64) -> Value {
        Value::Float(f)
    }

    #[test]
    fn membership_in_a_list_uses_structural_equality() {
        let xs = Value::list(vec![int(1), int(2), int(3)]);
        assert!(matches!(
            in_(&int(2), &xs.clone()).unwrap(),
            Value::Bool(true)
        ));
        assert!(matches!(
            in_(&int(9), &xs.clone()).unwrap(),
            Value::Bool(false)
        ));
        assert!(matches!(
            in_(&int(1), &Value::list(vec![float(1.0)])).unwrap(),
            Value::Bool(true)
        ));
    }

    #[test]
    fn membership_in_a_dict_tests_keys() {
        let mut map = crate::ordered_map::OrderedMap::new();
        map.insert("name".to_string(), Value::str("kabosu"));
        let d = Value::dict(map);
        assert!(matches!(
            in_(&Value::str("name"), &d.clone()).unwrap(),
            Value::Bool(true)
        ));
        assert!(matches!(
            in_(&Value::str("age"), &d.clone()).unwrap(),
            Value::Bool(false)
        ));
        assert!(matches!(in_(&int(1), &d).unwrap(), Value::Bool(false)));
    }

    #[test]
    fn membership_in_a_string_is_substring() {
        let s = Value::str("kabosu");
        assert!(matches!(
            in_(&Value::str("bos"), &s.clone()).unwrap(),
            Value::Bool(true)
        ));
        assert!(matches!(
            in_(&Value::str("xyz"), &s.clone()).unwrap(),
            Value::Bool(false)
        ));
        assert_eq!(in_(&int(1), &s).unwrap_err().kind, ErrorKind::TypeError);
    }

    #[test]
    fn membership_against_a_non_container_is_a_type_error() {
        assert_eq!(
            in_(&int(5), &int(5)).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            in_(&int(1), &Value::None).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn not_in_negates_membership() {
        let xs = Value::list(vec![int(1), int(2)]);
        assert!(matches!(
            not_in(&int(2), &xs.clone()).unwrap(),
            Value::Bool(false)
        ));
        assert!(matches!(not_in(&int(9), &xs).unwrap(), Value::Bool(true)));
        assert_eq!(
            not_in(&int(5), &int(5)).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }
}
