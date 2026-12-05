//! The builtins that take anything a `for` loop walks: `list`, `sorted`, `sum`,
//! `min`, `max`, `enumerate`, and `zip`. Each walks its argument the way a loop
//! does, so a Range is never stored unless the result holds its Ints.

use crate::args::needs;
use crate::error::{DogeError, DogeResult};
use crate::functions::Engine;
use crate::methods::{extreme, sort_values};
use crate::ops::{add, iter_arg, walk_arg, Walk};
use crate::value::Value;

/// `list()` is empty; `list(items)` is a new List of what a `for` loop walks.
pub fn to_list(items: Option<&Value>) -> DogeResult {
    match items {
        None => Ok(Value::list(Vec::new())),
        Some(items) => iter_arg("list", items.clone()).map(Value::list),
    }
}

/// A new List in the order `List.sort` gives, by `key` when it is not `none`.
pub fn sorted(items: &Value, key: &Value, reverse: &Value, engine: &mut dyn Engine) -> DogeResult {
    let elements = iter_arg("sorted", items.clone())?;
    let reverse = match reverse {
        Value::None | Value::Bool(false) => false,
        Value::Bool(true) => true,
        other => return Err(needs("sorted", "a Bool for reverse", other)),
    };
    let call = &mut |f, args| engine.call(f, args);
    sort_values("sorted", elements, key_fn(key), reverse, call).map(Value::list)
}

/// The numbers added in order, starting from the Int `0`, so the result has the
/// type `+` gives.
pub fn sum(items: &Value) -> DogeResult {
    let mut total = Value::int(0);
    for (at, element) in walk_arg("sum", items.clone())?.enumerate() {
        match element {
            Value::Int(_) | Value::Float(_) | Value::Decimal(_) => {
                total = add(&total, &element, &mut crate::NoHooks)?
            }
            Value::Str(_) => {
                return Err(DogeError::type_error(format!(
                    "sum adds numbers, but element {at} is a Str"
                ))
                .with_hint("to glue Strs use join: parts.join(\"\")"))
            }
            other => {
                return Err(DogeError::type_error(format!(
                    "sum adds numbers, but element {at} is {}",
                    other.describe()
                )))
            }
        }
    }
    Ok(total)
}

/// The first smallest element in the order `List.sort` gives (by `key` when it
/// is not `none`), so a NaN is the smallest only when every element is one.
pub fn min(items: &Value, key: &Value, engine: &mut dyn Engine) -> DogeResult {
    pick_extreme("min", items, key, false, engine)
}

/// The first largest element in the order `List.sort` gives, so a NaN wins.
pub fn max(items: &Value, key: &Value, engine: &mut dyn Engine) -> DogeResult {
    pick_extreme("max", items, key, true, engine)
}

fn pick_extreme(
    label: &str,
    items: &Value,
    key: &Value,
    largest: bool,
    engine: &mut dyn Engine,
) -> DogeResult {
    let elements = iter_arg(label, items.clone())?;
    let call = &mut |f, args| engine.call(f, args);
    extreme(label, elements, key_fn(key), largest, call)?.ok_or_else(|| {
        DogeError::value_error(format!(
            "{label} of an empty {} has no answer",
            items.type_name()
        ))
        .with_hint("check that it has elements first: if xs:")
    })
}

fn key_fn(key: &Value) -> Option<&Value> {
    (!matches!(key, Value::None)).then_some(key)
}

/// `[index, element]` pairs, counting from `start` (`0` when it is `none`).
pub fn enumerate(items: &Value, start: &Value) -> DogeResult {
    let elements = iter_arg("enumerate", items.clone())?;
    let first = match start {
        Value::None => Value::int(0),
        Value::Int(_) => start.clone(),
        other => return Err(needs("enumerate", "an Int start", other)),
    };
    let mut pairs = Vec::with_capacity(elements.len());
    let mut index = first;
    for element in elements {
        let next = add(&index, &Value::int(1), &mut crate::NoHooks)?;
        pairs.push(Value::list(vec![index, element]));
        index = next;
    }
    Ok(Value::list(pairs))
}

/// One List per position, holding each argument's element there; it stops at
/// the end of the shortest, so `zip(xs, xs[1:])` pairs neighbours.
pub fn zip(iterables: &[Value]) -> DogeResult {
    let mut walks: Vec<Walk> = iterables
        .iter()
        .map(|items| walk_arg("zip", items.clone()))
        .collect::<DogeResult<_>>()?;
    let mut rows = Vec::new();
    if walks.is_empty() {
        return Ok(Value::list(rows));
    }
    loop {
        let mut row = Vec::with_capacity(walks.len());
        for walk in &mut walks {
            match walk.next() {
                Some(element) => row.push(element),
                None => return Ok(Value::list(rows)),
            }
        }
        rows.push(Value::list(row));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::value::Range;

    struct NoCalls;

    impl Engine for NoCalls {
        fn call(&mut self, _: Value, _: Vec<Value>) -> DogeResult {
            Err(DogeError::type_error("no calls in these tests"))
        }

        fn inherits(&self, _: u32, _: u32) -> bool {
            false
        }

        fn has_method(&self, _: u32, _: &str) -> bool {
            false
        }
    }

    fn ints(ns: &[i64]) -> Value {
        Value::list(ns.iter().map(|&n| Value::int(n)).collect())
    }

    fn range(start: i64, stop: i64) -> Value {
        Value::range(Range::new(start, stop, 1).unwrap())
    }

    #[test]
    fn list_materializes_any_iterable() {
        assert_eq!(to_list(None).unwrap().to_string(), "[]");
        assert_eq!(
            to_list(Some(&range(0, 3))).unwrap().to_string(),
            "[0, 1, 2]"
        );
        assert_eq!(
            to_list(Some(&Value::str("ab"))).unwrap().to_string(),
            r#"["a", "b"]"#
        );
        let huge = Value::range(Range::new(0, i64::MAX, 1).unwrap());
        assert_eq!(to_list(Some(&huge)).unwrap_err().kind, ErrorKind::Overflow);
        assert_eq!(
            to_list(Some(&Value::int(3))).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn sum_adds_numbers_and_names_a_str() {
        assert_eq!(sum(&ints(&[])).unwrap().to_string(), "0");
        assert_eq!(sum(&range(1, 5)).unwrap().to_string(), "10");
        let mixed = Value::list(vec![Value::int(1), Value::Float(0.5)]);
        assert_eq!(sum(&mixed).unwrap().to_string(), "1.5");
        let text = Value::list(vec![Value::int(1), Value::str("a")]);
        let err = sum(&text).unwrap_err();
        assert_eq!(err.message, "sum adds numbers, but element 1 is a Str");
        assert!(err.hint().is_some_and(|hint| hint.contains("join")));
    }

    #[test]
    fn min_and_max_follow_the_sort_order() {
        let mut engine = NoCalls;
        let xs = ints(&[3, 1, 2]);
        assert_eq!(
            min(&xs, &Value::None, &mut engine).unwrap().to_string(),
            "1"
        );
        assert_eq!(
            max(&xs, &Value::None, &mut engine).unwrap().to_string(),
            "3"
        );
        let nan = Value::list(vec![Value::Float(f64::NAN), Value::int(1)]);
        assert_eq!(
            min(&nan, &Value::None, &mut engine).unwrap().to_string(),
            "1"
        );
        assert_eq!(
            max(&nan, &Value::None, &mut engine).unwrap().to_string(),
            "NaN"
        );
        let err = max(&ints(&[]), &Value::None, &mut engine).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(err.message, "max of an empty List has no answer");
    }

    #[test]
    fn enumerate_counts_from_start() {
        let pairs = enumerate(&Value::str("ab"), &Value::int(1)).unwrap();
        assert_eq!(pairs.to_string(), r#"[[1, "a"], [2, "b"]]"#);
        let err = enumerate(&Value::str("ab"), &Value::str("1")).unwrap_err();
        assert_eq!(err.message, "enumerate needs an Int start, got a Str");
    }

    #[test]
    fn zip_stops_at_the_shortest() {
        let rows = zip(&[ints(&[1, 2, 3]), Value::str("ab")]).unwrap();
        assert_eq!(rows.to_string(), r#"[[1, "a"], [2, "b"]]"#);
        let huge = Value::range(Range::new(0, i64::MAX, 1).unwrap());
        assert_eq!(zip(&[huge, ints(&[7])]).unwrap().to_string(), "[[0, 7]]");
        assert_eq!(zip(&[]).unwrap().to_string(), "[]");
    }
}
