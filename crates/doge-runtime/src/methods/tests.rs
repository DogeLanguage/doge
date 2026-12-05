use super::*;
use crate::error::ErrorKind;
use crate::ordered_map::OrderedMap;
use bigdecimal::ToPrimitive;

fn list(items: Vec<Value>) -> Value {
    Value::list(items)
}

fn dict(pairs: &[(&str, Value)]) -> Value {
    let mut m = OrderedMap::new();
    for (k, v) in pairs {
        m.insert((*k).to_string(), v.clone());
    }
    Value::dict(m)
}

fn call(recv: &Value, name: &str, args: Vec<Value>) -> DogeResult {
    builtin_method(recv, name, args.into(), &mut crate::functions::NoProgram)
}

#[test]
fn append_and_pop_mutate_in_place() {
    let xs = list(vec![Value::int(1)]);
    assert!(matches!(
        call(&xs, "append", vec![Value::int(2)]).unwrap(),
        Value::None
    ));
    assert!(crate::values_equal(
        &call(&xs, "pop", vec![]).unwrap(),
        &Value::int(2)
    ));
    assert!(crate::values_equal(
        &call(&xs, "pop", vec![]).unwrap(),
        &Value::int(1)
    ));
    assert_eq!(
        call(&xs, "pop", vec![]).unwrap_err().kind,
        ErrorKind::IndexOutOfBounds
    );
}

#[test]
fn insert_places_and_bounds_check() {
    let xs = list(vec![Value::int(1), Value::int(3)]);
    call(&xs, "insert", vec![Value::int(1), Value::int(2)]).unwrap();
    call(&xs, "insert", vec![Value::int(0), Value::int(0)]).unwrap();
    call(&xs, "insert", vec![Value::int(4), Value::int(4)]).unwrap();
    call(&xs, "insert", vec![Value::int(-1), Value::int(9)]).unwrap();
    if let Value::List(items) = &xs {
        let got: Vec<i64> = items
            .borrow()
            .iter()
            .map(|v| match v {
                Value::Int(n) => n.to_i64().unwrap(),
                _ => panic!("expected Int"),
            })
            .collect();
        assert_eq!(got, [0, 1, 2, 3, 9, 4]);
    }
    assert_eq!(
        call(&xs, "insert", vec![Value::int(99), Value::int(0)])
            .unwrap_err()
            .kind,
        ErrorKind::IndexOutOfBounds
    );
    assert_eq!(
        call(&xs, "insert", vec![Value::str("x"), Value::int(0)])
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
}

#[test]
fn remove_and_index_of_hit_and_miss() {
    let xs = list(vec![Value::int(1), Value::int(2), Value::int(2)]);
    assert!(crate::values_equal(
        &call(&xs, "index_of", vec![Value::int(2)]).unwrap(),
        &Value::int(1)
    ));
    call(&xs, "remove", vec![Value::int(2)]).unwrap();
    if let Value::List(items) = &xs {
        assert_eq!(items.borrow().len(), 2);
    }
    assert_eq!(
        call(&xs, "remove", vec![Value::int(7)]).unwrap_err().kind,
        ErrorKind::ValueError
    );
    assert!(matches!(
        call(&xs, "index_of", vec![Value::int(7)]).unwrap(),
        Value::None
    ));
}

#[test]
fn index_of_searches_from_start_and_counts_a_negative_start_from_the_end() {
    let xs = list(vec![Value::int(2), Value::int(5), Value::int(2)]);
    let at = |args| call(&xs, "index_of", args).unwrap().to_string();
    assert_eq!(at(vec![Value::int(2), Value::int(1)]), "2");
    assert_eq!(at(vec![Value::int(2), Value::int(-1)]), "2");
    assert_eq!(at(vec![Value::int(2), Value::int(-9)]), "0");
    assert_eq!(at(vec![Value::int(2), Value::int(9)]), "none");
    assert_eq!(
        call(&xs, "index_of", vec![Value::int(2), Value::str("1")])
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
}

#[test]
fn join_on_the_separator_hints_the_list_form() {
    let err = call(&Value::str(", "), "join", vec![list(vec![])]).unwrap_err();
    assert_eq!(err.message, "a Str has no method join");
    assert_eq!(
        err.hint(),
        Some("join is a List method: call it on the List, as parts.join(\", \")")
    );
}

#[test]
fn join_builds_a_str_from_str_items() {
    let parts = list(vec![Value::str("much"), Value::str("wow")]);
    assert_eq!(
        call(&parts, "join", vec![Value::str(" & ")])
            .unwrap()
            .to_string(),
        "much & wow"
    );
    assert_eq!(call(&parts, "join", vec![]).unwrap().to_string(), "muchwow");
    assert_eq!(call(&list(vec![]), "join", vec![]).unwrap().to_string(), "");
    let mixed = list(vec![Value::str("a"), Value::int(1)]);
    assert_eq!(
        call(&mixed, "join", vec![]).unwrap_err().kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        call(&parts, "join", vec![Value::int(1)]).unwrap_err().kind,
        ErrorKind::TypeError
    );
}

#[test]
fn sort_orders_numbers_and_strings_and_rejects_mixed() {
    let nums = list(vec![Value::int(3), Value::Float(1.5), Value::int(2)]);
    call(&nums, "sort", vec![]).unwrap();
    if let Value::List(items) = &nums {
        let items = items.borrow();
        assert!(matches!(items[0], Value::Float(f) if f == 1.5));
        assert!(crate::values_equal(&items[2], &Value::int(3)));
    }
    let mixed = list(vec![Value::int(1), Value::str("x")]);
    assert_eq!(
        call(&mixed, "sort", vec![]).unwrap_err().kind,
        ErrorKind::TypeError
    );
}

#[test]
fn reverse_contains_and_clear() {
    let xs = list(vec![Value::int(1), Value::int(2), Value::int(3)]);
    call(&xs, "reverse", vec![]).unwrap();
    if let Value::List(items) = &xs {
        assert!(crate::values_equal(&items.borrow()[0], &Value::int(3)));
    }
    assert!(matches!(
        call(&xs, "contains", vec![Value::int(2)]).unwrap(),
        Value::Bool(true)
    ));
    assert!(matches!(
        call(&xs, "contains", vec![Value::int(9)]).unwrap(),
        Value::Bool(false)
    ));
    call(&xs, "clear", vec![]).unwrap();
    if let Value::List(items) = &xs {
        assert!(items.borrow().is_empty());
    }
}

#[test]
fn dict_keys_values_items_in_insertion_order() {
    let d = dict(&[
        ("name", Value::str("kabosu")),
        ("kind", Value::str("shibe")),
        ("age", Value::int(7)),
    ]);
    let keys = call(&d, "keys", vec![]).unwrap();
    if let Value::List(items) = &keys {
        let got: Vec<String> = items.borrow().iter().map(|v| v.to_string()).collect();
        assert_eq!(got, ["name", "kind", "age"]);
    } else {
        panic!("expected a List");
    }
    let values = call(&d, "values", vec![]).unwrap();
    assert!(matches!(values, Value::List(_)));
    let items = call(&d, "items", vec![]).unwrap();
    if let Value::List(pairs) = &items {
        let first = pairs.borrow()[0].clone();
        assert!(matches!(first, Value::List(_)));
    } else {
        panic!("expected a List of pairs");
    }
}

#[test]
fn dict_has_pop_and_clear() {
    let d = dict(&[("a", Value::int(1)), ("b", Value::int(2))]);
    assert!(matches!(
        call(&d, "has", vec![Value::str("a")]).unwrap(),
        Value::Bool(true)
    ));
    assert!(matches!(
        call(&d, "has", vec![Value::str("z")]).unwrap(),
        Value::Bool(false)
    ));
    assert!(crate::values_equal(
        &call(&d, "pop", vec![Value::str("a")]).unwrap(),
        &Value::int(1)
    ));
    assert_eq!(
        call(&d, "pop", vec![Value::str("z")]).unwrap_err().kind,
        ErrorKind::KeyError
    );
    assert_eq!(
        call(&d, "pop", vec![Value::str("z"), Value::int(0)])
            .unwrap()
            .to_string(),
        "0"
    );
    assert!(matches!(
        call(&d, "has", vec![Value::int(1)]).unwrap(),
        Value::Bool(false)
    ));
    assert_eq!(
        call(&d, "has", vec![Value::Float(1.5)]).unwrap_err().kind,
        ErrorKind::TypeError
    );
    call(&d, "clear", vec![]).unwrap();
    if let Value::Dict(entries) = &d {
        assert!(entries.borrow().is_empty());
    }
}

#[test]
fn arity_unknown_method_and_non_collection() {
    let xs = list(vec![]);
    assert_eq!(
        call(&xs, "append", vec![]).unwrap_err().message,
        "List.append takes 1 argument, got 0"
    );
    let err = call(&xs, "flop", vec![]).unwrap_err();
    assert_eq!(err.kind, ErrorKind::AttrError);
    assert_eq!(err.message, "a List has no method flop");
    let err = call(&Value::int(5), "append", vec![Value::int(1)]).unwrap_err();
    assert_eq!(err.kind, ErrorKind::AttrError);
    assert_eq!(err.message, "an Int has no methods");
}

#[test]
fn has_builtin_method_agrees_with_the_dispatch_tables() {
    // A real method called with no arguments fails on arity or type, never with
    // "has no method".
    let xs = list(vec![]);
    for name in list::LIST_METHODS.iter().map(|method| method.name) {
        assert!(has_builtin_method(&xs, name));
        if let Err(e) = call(&xs, name, vec![]) {
            assert_ne!(e.message, format!("a List has no method {name}"));
        }
    }
    let d = dict(&[]);
    for name in dict::DICT_METHODS.iter().map(|method| method.name) {
        assert!(has_builtin_method(&d, name));
        if let Err(e) = call(&d, name, vec![]) {
            assert_ne!(e.message, format!("a Dict has no method {name}"));
        }
    }
    let set = Value::set_from_items(vec![]).unwrap();
    for name in set::SET_METHODS.iter().map(|method| method.name) {
        assert!(has_builtin_method(&set, name));
        if let Err(e) = call(&set, name, vec![]) {
            assert_ne!(e.message, format!("a Set has no method {name}"));
        }
    }
    let s = Value::str("");
    for name in str::STR_METHODS.iter().map(|method| method.name) {
        assert!(has_builtin_method(&s, name));
        if let Err(e) = call(&s, name, vec![]) {
            assert_ne!(e.message, format!("a Str has no method {name}"));
        }
    }
    let b = Value::bytes([]);
    for name in bytes::BYTES_METHODS.iter().map(|method| method.name) {
        assert!(has_builtin_method(&b, name));
        if let Err(e) = call(&b, name, vec![]) {
            assert_ne!(e.message, format!("a Bytes has no method {name}"));
        }
    }
    assert!(!has_builtin_method(&xs, "nope"));
    assert!(!has_builtin_method(&Value::int(1), "append"));
}

#[test]
fn dict_get_copy_and_update() {
    let d = dict(&[("a", Value::int(1)), ("b", Value::int(2))]);
    assert_eq!(
        call(&d, "get", vec![Value::str("a")]).unwrap().to_string(),
        "1"
    );
    assert!(matches!(
        call(&d, "get", vec![Value::str("z")]).unwrap(),
        Value::None
    ));
    assert_eq!(
        call(&d, "get", vec![Value::str("z"), Value::int(0)])
            .unwrap()
            .to_string(),
        "0"
    );
    let copy = call(&d, "copy", vec![]).unwrap();
    call(&copy, "clear", vec![]).unwrap();
    assert_eq!(d.to_string(), "{\"a\": 1, \"b\": 2}");
    let more = dict(&[("c", Value::int(3)), ("a", Value::int(9))]);
    call(&d, "update", vec![more]).unwrap();
    assert_eq!(d.to_string(), "{\"a\": 9, \"b\": 2, \"c\": 3}");
    let err = call(&d, "update", vec![list(vec![])]).unwrap_err();
    assert_eq!(err.message, "Dict.update needs a Dict, got a List");
}

#[test]
fn list_pop_at_extend_copy_and_count() {
    let xs = list(vec![Value::int(5), Value::int(6), Value::int(7)]);
    assert_eq!(
        call(&xs, "pop", vec![Value::int(0)]).unwrap().to_string(),
        "5"
    );
    assert_eq!(
        call(&xs, "pop", vec![Value::int(-1)]).unwrap().to_string(),
        "7"
    );
    let err = call(&xs, "pop", vec![Value::int(3)]).unwrap_err();
    assert_eq!(err.message, "index 3 is out of bounds for length 1");
    call(&xs, "extend", vec![Value::str("ab")]).unwrap();
    call(&xs, "extend", vec![xs.clone()]).unwrap();
    assert_eq!(xs.to_string(), "[6, \"a\", \"b\", 6, \"a\", \"b\"]");
    assert_eq!(
        call(&xs, "count", vec![Value::int(6)]).unwrap().to_string(),
        "2"
    );
    let copy = call(&xs, "copy", vec![]).unwrap();
    call(&copy, "clear", vec![]).unwrap();
    assert_eq!(len(&xs), 6);
    let err = call(&xs, "extend", vec![Value::int(1)]).unwrap_err();
    assert_eq!(
        err.message,
        "List.extend needs a List, Str, Dict, Set, Range, or Bytes to loop over, got an Int"
    );
}

#[test]
fn reverse_sort_keeps_ties_in_their_original_order() {
    let pairs = list(vec![
        list(vec![Value::int(1), Value::str("a")]),
        list(vec![Value::int(2), Value::str("b")]),
        list(vec![Value::int(1), Value::str("c")]),
    ]);
    let first = Value::function(0, "first", vec![]);
    builtin_method(
        &pairs,
        "sort",
        vec![first, Value::Bool(true)].into(),
        &mut crate::functions::Calls(|_, args: Vec<Value>| {
            crate::index_get(&args[0], &Value::int(0))
        }),
    )
    .unwrap();
    assert_eq!(pairs.to_string(), "[[2, \"b\"], [1, \"a\"], [1, \"c\"]]");
    let err = call(&pairs, "sort", vec![Value::None, Value::int(1)]).unwrap_err();
    assert_eq!(
        err.message,
        "List.sort needs a Bool for reverse, got an Int"
    );
}

#[test]
fn set_add_remove_copy_and_subset() {
    let s = Value::set_from_items(vec![Value::int(1), Value::int(2)]).unwrap();
    call(&s, "add", vec![Value::int(2)]).unwrap();
    call(&s, "add", vec![Value::str("x")]).unwrap();
    assert_eq!(s.to_string(), "{1, 2, \"x\"}");
    call(&s, "remove", vec![Value::int(1)]).unwrap();
    let err = call(&s, "remove", vec![Value::int(1)]).unwrap_err();
    assert_eq!(
        (err.kind, err.message.as_str()),
        (ErrorKind::KeyError, "the Set has no element 1")
    );
    let copy = call(&s, "copy", vec![]).unwrap();
    assert!(matches!(
        call(&copy, "is_subset", vec![s.clone()]).unwrap(),
        Value::Bool(true)
    ));
    call(&copy, "clear", vec![]).unwrap();
    assert_eq!(copy.to_string(), "set()");
    assert_eq!(len(&s), 2);
    let err = call(&s, "add", vec![list(vec![])]).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeError);
}

fn len(v: &Value) -> usize {
    crate::builtins::len(v)
        .unwrap()
        .to_string()
        .parse()
        .unwrap()
}

#[test]
fn optional_method_parameters_bind_by_name() {
    let keyed = |recv: &Value, name: &str, args: Vec<Value>, keywords| {
        builtin_method(
            recv,
            name,
            CallArgs::keyed(args, keywords),
            &mut crate::functions::NoProgram,
        )
    };
    let xs = list(vec![Value::int(1), Value::int(3), Value::int(2)]);
    keyed(&xs, "sort", vec![], vec![("reverse", Value::Bool(true))]).unwrap();
    assert_eq!(xs.to_string(), "[3, 2, 1]");
    let padded = keyed(
        &Value::str("7"),
        "pad_start",
        vec![Value::int(3)],
        vec![("fill", Value::str("0"))],
    );
    assert_eq!(padded.unwrap().to_string(), "007");
    let err = keyed(&xs, "index_of", vec![], vec![("item", Value::int(1))]).unwrap_err();
    assert_eq!(
        err.message,
        "List.index_of takes item by position, not by keyword"
    );
    let err = keyed(&xs, "flop", vec![], vec![("x", Value::int(1))]).unwrap_err();
    assert_eq!(err.message, "a List has no method flop");
}
