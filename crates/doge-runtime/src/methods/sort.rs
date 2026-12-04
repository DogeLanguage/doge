//! Sorting runs on a snapshot: keys are computed first (the key function is user
//! code and may touch the list), then every key is validated so the comparator is
//! a total order, because a broken order could make std's sort panic.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::rc::Rc;

use crate::error::{DogeError, DogeResult};
use crate::ops::{is_nan, nested_too_deep, order, NESTING_LIMIT};
use crate::value::Value;

/// Why a column of keys cannot be sorted.
enum Unsortable {
    /// What was wrong, e.g. `an Int and a Str at position [1]`.
    Mixed(String),
    /// A Decimal beside a Float, with the position as in `Mixed`.
    Inexact(String),
    /// Lists nested past [`NESTING_LIMIT`], as a List that contains itself is.
    TooDeep,
}

#[derive(Clone, Copy, PartialEq)]
enum SortClass {
    Number,
    Str,
    Bytes,
    List,
}

/// `reverse` sorts descending and keeps equal elements in their original order,
/// unlike sorting and then reversing.
pub(super) fn sort_list(
    items: &Rc<RefCell<Vec<Value>>>,
    key: Option<Value>,
    reverse: bool,
    call: &mut dyn FnMut(Value, Vec<Value>) -> DogeResult,
) -> DogeResult<()> {
    let elements = items.borrow().clone();
    let sorted = sort_values("List.sort", elements, key.as_ref(), reverse, call)?;
    *items.borrow_mut() = sorted;
    Ok(())
}

/// `elements` in sort order, by `key` when given; `label` names the caller in
/// errors. Stable, also when `reverse`.
pub(crate) fn sort_values(
    label: &str,
    elements: Vec<Value>,
    key: Option<&Value>,
    reverse: bool,
    call: &mut dyn FnMut(Value, Vec<Value>) -> DogeResult,
) -> DogeResult<Vec<Value>> {
    let mut pairs = keyed(label, elements, key, call)?;
    if reverse {
        pairs.sort_by(|a, b| sort_order(&b.0, &a.0));
    } else {
        pairs.sort_by(|a, b| sort_order(&a.0, &b.0));
    }
    Ok(pairs.into_iter().map(|(_, e)| e).collect())
}

/// The first element that sorts before every other (`largest` false) or after
/// every other (`largest` true), so a NaN is never the smallest and always the
/// largest; `None` when there are no elements.
pub(crate) fn extreme(
    label: &str,
    elements: Vec<Value>,
    key: Option<&Value>,
    largest: bool,
    call: &mut dyn FnMut(Value, Vec<Value>) -> DogeResult,
) -> DogeResult<Option<Value>> {
    let wanted = if largest {
        Ordering::Greater
    } else {
        Ordering::Less
    };
    let mut best: Option<(Value, Value)> = None;
    for pair in keyed(label, elements, key, call)? {
        match &best {
            Some(current) if sort_order(&pair.0, &current.0) != wanted => {}
            _ => best = Some(pair),
        }
    }
    Ok(best.map(|(_, element)| element))
}

/// Each element paired with its sort key, every key checked to share one class
/// so that the comparator is a total order.
fn keyed(
    label: &str,
    elements: Vec<Value>,
    key: Option<&Value>,
    call: &mut dyn FnMut(Value, Vec<Value>) -> DogeResult,
) -> DogeResult<Vec<(Value, Value)>> {
    let mut pairs = Vec::with_capacity(elements.len());
    match key {
        Some(f) => {
            if !matches!(
                f,
                Value::Function(_) | Value::Class(_) | Value::BoundMethod(_)
            ) {
                return Err(DogeError::type_error(format!(
                    "{label} key must be a function, got {}",
                    f.describe()
                )));
            }
            for element in elements {
                pairs.push((call(f.clone(), vec![element.clone()])?, element));
            }
        }
        None => pairs.extend(elements.into_iter().map(|e| (e.clone(), e))),
    }
    let keys: Vec<Value> = pairs.iter().map(|(k, _)| k.clone()).collect();
    validate_keys(&keys, &mut Vec::new()).map_err(|problem| {
        let mixed = |what: &str| {
            let subject = if key.is_some() {
                format!("{label} keys must be")
            } else {
                format!("{label} needs")
            };
            DogeError::type_error(format!(
                "{subject} all numbers, all Strs, all Bytes, or all Lists, but found {what}"
            ))
        };
        match problem {
            Unsortable::TooDeep => nested_too_deep("sort"),
            Unsortable::Mixed(what) => mixed(&what),
            Unsortable::Inexact(at) => mixed(&format!("a Decimal and a Float{at}"))
                .with_hint("convert one with dec() or float()"),
        }
    })?;
    Ok(pairs)
}

/// `<` and friends on two Lists: the order `sort` would put them in, so a pair
/// `sort` rejects is a catchable `TypeError` here too.
pub(crate) fn list_order(a: &Value, b: &Value) -> DogeResult<Ordering> {
    validate_keys(&[a.clone(), b.clone()], &mut Vec::new()).map_err(|problem| match problem {
        Unsortable::TooDeep => nested_too_deep("compare"),
        Unsortable::Mixed(what) => {
            DogeError::type_error(format!("cannot compare these Lists: they hold {what}"))
        }
        Unsortable::Inexact(at) => DogeError::type_error(format!(
            "cannot compare these Lists: they hold a Decimal and a Float{at}"
        ))
        .with_hint("convert one with dec() or float()"),
    })?;
    Ok(sort_order(a, b))
}

/// Recurses into List positions so item `i` of every List shares one class too.
fn validate_keys(column: &[Value], path: &mut Vec<usize>) -> Result<(), Unsortable> {
    let at = || {
        if path.is_empty() {
            String::new()
        } else {
            let indices: String = path.iter().map(|i| format!("[{i}]")).collect();
            format!(" at position {indices}")
        }
    };
    if path.len() >= NESTING_LIMIT {
        return Err(Unsortable::TooDeep);
    }
    let Some(first) = column.first() else {
        return Ok(());
    };
    let mixed = |what: String| Unsortable::Mixed(format!("{what}{}", at()));
    let class = sort_class(first).ok_or_else(|| mixed(first.describe()))?;
    for value in column {
        match sort_class(value) {
            Some(c) if c == class => {}
            Some(_) => {
                return Err(mixed(format!(
                    "{} and {}",
                    first.describe(),
                    value.describe()
                )))
            }
            None => return Err(mixed(value.describe())),
        }
    }
    if class == SortClass::Number && mixes_exactness(column) {
        return Err(Unsortable::Inexact(at()));
    }
    if class != SortClass::List {
        return Ok(());
    }
    let mut seen = HashSet::new();
    let lists: Vec<Vec<Value>> = column
        .iter()
        .filter_map(|v| match v {
            Value::List(l) if seen.insert(Rc::as_ptr(l)) => Some(l.borrow().clone()),
            _ => None,
        })
        .collect();
    let width = lists.iter().map(Vec::len).max().unwrap_or(0);
    for i in 0..width {
        let next: Vec<Value> = lists.iter().filter_map(|l| l.get(i).cloned()).collect();
        path.push(i);
        validate_keys(&next, path)?;
        path.pop();
    }
    Ok(())
}

/// A Decimal beside a Float compares through `f64`, which is not a total order
/// (two different Decimals can both equal one Float), so a column mixing them is
/// rejected.
fn mixes_exactness(column: &[Value]) -> bool {
    column.iter().any(|v| matches!(v, Value::Decimal(_)))
        && column.iter().any(|v| matches!(v, Value::Float(_)))
}

fn sort_class(value: &Value) -> Option<SortClass> {
    match value {
        Value::Int(_) | Value::Float(_) | Value::Decimal(_) => Some(SortClass::Number),
        Value::Str(_) => Some(SortClass::Str),
        Value::Bytes(_) => Some(SortClass::Bytes),
        Value::List(_) => Some(SortClass::List),
        _ => None,
    }
}

/// Lists compare item by item, a prefix first. A NaN has no order of its own, so
/// it sorts after every other number and level with another NaN. `order` cannot
/// fail on validated keys, so an error never reaches the fallback.
fn sort_order(a: &Value, b: &Value) -> Ordering {
    if let (Value::List(x), Value::List(y)) = (a, b) {
        let (x, y) = (x.borrow(), y.borrow());
        return x
            .iter()
            .zip(y.iter())
            .map(|(p, q)| sort_order(p, q))
            .find(|o| o.is_ne())
            .unwrap_or_else(|| x.len().cmp(&y.len()));
    }
    match order(a, b) {
        Ok(Some(ordering)) => ordering,
        _ => is_nan(a).cmp(&is_nan(b)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn ints(ns: &[i64]) -> Value {
        Value::list(ns.iter().map(|&n| Value::int(n)).collect())
    }

    fn no_calls(_: Value, _: Vec<Value>) -> DogeResult {
        panic!("no key function was given")
    }

    fn sorted(items: Vec<Value>) -> DogeResult<Vec<Value>> {
        let list = Rc::new(RefCell::new(items));
        sort_list(&list, None, false, &mut no_calls)?;
        let out = list.borrow().clone();
        Ok(out)
    }

    fn same(got: &[Value], want: &[Value]) -> bool {
        got.len() == want.len() && got.iter().zip(want).all(|(g, w)| crate::values_equal(g, w))
    }

    #[test]
    fn lists_compare_item_by_item_with_prefixes_first() {
        let got = sorted(vec![ints(&[2, 1]), ints(&[1, 5]), ints(&[1]), ints(&[])]).unwrap();
        assert!(same(
            &got,
            &[ints(&[]), ints(&[1]), ints(&[1, 5]), ints(&[2, 1])]
        ));
    }

    #[test]
    fn nested_lists_recurse() {
        let a = Value::list(vec![ints(&[1, 2]), Value::str("b")]);
        let b = Value::list(vec![ints(&[1, 1]), Value::str("z")]);
        let got = sorted(vec![a.clone(), b.clone()]).unwrap();
        assert!(same(&got, &[b, a]));
    }

    #[test]
    fn mixed_types_at_a_position_are_a_type_error() {
        let a = Value::list(vec![Value::int(1), Value::str("x")]);
        let b = Value::list(vec![Value::int(2), Value::int(3)]);
        let err = sorted(vec![a, b]).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(
            err.message,
            "List.sort needs all numbers, all Strs, all Bytes, or all Lists, but found a Str and an Int at position [1]"
        );
        let err = sorted(vec![Value::int(1), Value::str("x")]).unwrap_err();
        assert_eq!(
            err.message,
            "List.sort needs all numbers, all Strs, all Bytes, or all Lists, but found an Int and a Str"
        );
    }

    #[test]
    fn nan_sorts_after_every_other_number() {
        let nan = || Value::Float(f64::NAN);
        let got = sorted(vec![
            nan(),
            Value::Float(1.0),
            Value::Float(f64::INFINITY),
            nan(),
            Value::int(-3),
            Value::Float(f64::NEG_INFINITY),
        ])
        .unwrap();
        let shown: Vec<String> = got.iter().map(Value::to_string).collect();
        assert_eq!(shown, ["-inf", "-3", "1.0", "inf", "NaN", "NaN"]);
        let got = sorted(vec![
            Value::list(vec![nan(), Value::int(1)]),
            Value::list(vec![Value::Float(2.0), Value::int(0)]),
            Value::list(vec![nan(), Value::int(0)]),
        ])
        .unwrap();
        let shown: Vec<String> = got.iter().map(Value::to_string).collect();
        assert_eq!(shown, ["[2.0, 0]", "[NaN, 0]", "[NaN, 1]"]);
    }

    #[test]
    fn a_nan_beside_a_non_number_and_dicts_are_unsortable() {
        let err = sorted(vec![Value::Float(f64::NAN), Value::str("x")]).unwrap_err();
        assert_eq!(
            err.message,
            "List.sort needs all numbers, all Strs, all Bytes, or all Lists, but found a Float and a Str"
        );
        let dict = Value::dict(crate::ordered_map::OrderedMap::new());
        let err = sorted(vec![Value::list(vec![dict])]).unwrap_err();
        assert_eq!(
            err.message,
            "List.sort needs all numbers, all Strs, all Bytes, or all Lists, but found a Dict at position [0]"
        );
    }

    fn dec(text: &str) -> Value {
        Value::decimal(text.parse().unwrap())
    }

    #[test]
    fn decimals_sort_with_ints_and_bytes_sort_bytewise() {
        let got = sorted(vec![dec("2.50"), Value::int(1), dec("0.1"), Value::int(2)]).unwrap();
        assert!(same(
            &got,
            &[dec("0.1"), Value::int(1), Value::int(2), dec("2.50")]
        ));
        let got = sorted(vec![
            Value::bytes([2, 0]),
            Value::bytes([1, 9]),
            Value::bytes([1]),
        ])
        .unwrap();
        assert!(same(
            &got,
            &[
                Value::bytes([1]),
                Value::bytes([1, 9]),
                Value::bytes([2, 0])
            ]
        ));
    }

    #[test]
    fn a_decimal_beside_a_float_is_rejected() {
        let err = sorted(vec![dec("1.5"), Value::int(1), Value::Float(0.5)]).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(
            err.message,
            "List.sort needs all numbers, all Strs, all Bytes, or all Lists, but found a Decimal and a Float"
        );
        assert_eq!(err.hint(), Some("convert one with dec() or float()"));
        let err = sorted(vec![
            Value::list(vec![dec("1")]),
            Value::list(vec![Value::Float(1.0)]),
        ])
        .unwrap_err();
        assert!(err
            .message
            .ends_with("a Decimal and a Float at position [0]"));
    }

    #[test]
    fn ints_past_float_precision_sort_exactly_among_floats() {
        let two_53 = num_bigint::BigInt::from(1u64 << 53);
        let float = Value::Float(9_007_199_254_740_992.0);
        let got = sorted(vec![
            Value::int(&two_53 + 1),
            float.clone(),
            Value::int(two_53.clone()),
            Value::int(&two_53 - 1),
        ])
        .unwrap();
        assert!(same(
            &got,
            &[
                Value::int(&two_53 - 1),
                float,
                Value::int(two_53.clone()),
                Value::int(&two_53 + 1),
            ]
        ));
    }

    #[test]
    fn a_list_containing_itself_is_an_error_not_a_hang() {
        let xs = Value::list(vec![]);
        if let Value::List(l) = &xs {
            l.borrow_mut().push(xs.clone());
        }
        let err = sorted(vec![xs.clone(), xs]).unwrap_err();
        assert_eq!(err.kind, ErrorKind::RecursionLimit);
        assert_eq!(
            err.message,
            "cannot sort values nested more than 1000 deep (a List or Dict that contains itself nests forever)"
        );
    }

    #[test]
    fn key_sort_is_stable_and_keys_come_from_the_callback() {
        let records = vec![
            Value::list(vec![Value::str("a"), Value::int(2)]),
            Value::list(vec![Value::str("b"), Value::int(1)]),
            Value::list(vec![Value::str("c"), Value::int(2)]),
        ];
        let list = Rc::new(RefCell::new(records.clone()));
        let mut second = |_: Value, args: Vec<Value>| match &args[0] {
            Value::List(r) => Ok(r.borrow()[1].clone()),
            _ => unreachable!(),
        };
        let key = Value::function(0, "second", vec![]);
        sort_list(&list, Some(key), false, &mut second).unwrap();
        let want = [records[1].clone(), records[0].clone(), records[2].clone()];
        assert!(same(&list.borrow(), &want));
    }

    #[test]
    fn key_errors_propagate_and_non_functions_are_rejected() {
        let list = Rc::new(RefCell::new(vec![Value::int(1)]));
        let mut failing = |_: Value, _: Vec<Value>| Err(DogeError::value_error("boom"));
        let key = Value::function(0, "f", vec![]);
        let err = sort_list(&list, Some(key), false, &mut failing).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(err.message, "boom");
        let err = sort_list(&list, Some(Value::int(3)), false, &mut no_calls).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(err.message, "List.sort key must be a function, got an Int");
    }

    #[test]
    fn a_key_function_that_mutates_the_list_is_overwritten_by_the_sorted_snapshot() {
        let list = Rc::new(RefCell::new(vec![Value::int(2), Value::int(1)]));
        let shared = Rc::clone(&list);
        let mut meddling = |_: Value, args: Vec<Value>| {
            shared.borrow_mut().push(Value::int(99));
            Ok(args[0].clone())
        };
        let key = Value::function(0, "f", vec![]);
        sort_list(&list, Some(key), false, &mut meddling).unwrap();
        assert!(same(&list.borrow(), &[Value::int(1), Value::int(2)]));
    }
}
