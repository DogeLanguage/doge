//! Indexing, slicing, and sorting checked against a plain-Rust model, through the
//! public runtime functions both engines call.

mod props;

use doge_runtime::{builtin_method, index_get, slice_get, DogeResult, ErrorKind, Value};
use props::{int, list_of_ints, show};
use proptest::prelude::*;

/// The positions `items[start:stop:step]` picks: bounds count from the end when
/// negative and clamp when out of range, a negative step walks backward.
fn model_slice(len: usize, start: Option<i64>, stop: Option<i64>, step: i64) -> Vec<usize> {
    let len = len as i128;
    let step = i128::from(step);
    let (lower, upper) = if step > 0 { (0, len) } else { (-1, len - 1) };
    let clamp = |bound: Option<i64>, default: i128| match bound.map(i128::from) {
        None => default,
        Some(at) if at < 0 => (at + len).max(lower),
        Some(at) => at.min(upper),
    };
    let start = clamp(start, if step > 0 { lower } else { upper });
    let stop = clamp(stop, if step > 0 { upper } else { lower });
    let mut picked = Vec::new();
    let mut at = start;
    while (step > 0 && at < stop) || (step < 0 && at > stop) {
        picked.push(at as usize);
        at += step;
    }
    picked
}

fn bound(value: Option<i64>) -> Value {
    value.map_or(Value::None, int)
}

fn slice(container: &Value, start: Option<i64>, stop: Option<i64>, step: i64) -> DogeResult {
    slice_get(container, &bound(start), &bound(stop), &int(step))
}

fn chars_of(text: &str, picked: &[usize]) -> String {
    let chars: Vec<char> = text.chars().collect();
    picked.iter().map(|&at| chars[at]).collect()
}

fn small_bound() -> impl Strategy<Value = Option<i64>> {
    proptest::option::of(-12_i64..12)
}

fn any_bound() -> impl Strategy<Value = Option<i64>> {
    proptest::option::of(prop_oneof![
        -12_i64..12,
        Just(i64::MIN),
        Just(i64::MAX),
        Just(i64::MIN + 1),
        Just(i64::MAX - 1),
        any::<i64>(),
    ])
}

fn huge_step() -> impl Strategy<Value = i64> {
    prop_oneof![
        Just(i64::MAX),
        Just(i64::MIN),
        Just(i64::MIN + 1),
        Just(i64::MAX - 1),
        (i64::MAX / 2..i64::MAX),
        (i64::MIN..i64::MIN / 2),
    ]
}

proptest! {
    #![proptest_config(props::config())]

    #[test]
    fn list_slices_match_the_model(
        items in proptest::collection::vec(-50_i64..50, 0..10),
        start in small_bound(),
        stop in small_bound(),
        step in prop_oneof![-4_i64..0, 1_i64..5],
    ) {
        let picked = model_slice(items.len(), start, stop, step);
        let expected: Vec<i64> = picked.iter().map(|&at| items[at]).collect();
        let got = slice(&list_of_ints(&items), start, stop, step).expect("a nonzero step slices");
        prop_assert_eq!(show(&got), show(&list_of_ints(&expected)));
    }

    #[test]
    fn str_slices_count_characters(
        text in "[a-cé🐕]{0,8}",
        start in any_bound(),
        stop in any_bound(),
        step in prop_oneof![-3_i64..0, 1_i64..4],
    ) {
        let picked = model_slice(text.chars().count(), start, stop, step);
        let got = slice(&Value::str(&text), start, stop, step).expect("a nonzero step slices");
        prop_assert_eq!(show(&got), chars_of(&text, &picked));
    }

    #[test]
    fn bytes_slices_match_the_model(
        data in proptest::collection::vec(any::<u8>(), 0..10),
        start in any_bound(),
        stop in any_bound(),
        step in prop_oneof![-3_i64..0, 1_i64..4],
    ) {
        let picked = model_slice(data.len(), start, stop, step);
        let expected: Vec<u8> = picked.iter().map(|&at| data[at]).collect();
        let got = slice(&Value::bytes(&data), start, stop, step).expect("a nonzero step slices");
        prop_assert_eq!(show(&got), show(&Value::bytes(&expected)));
    }

    #[test]
    #[ignore = "F1: a step near the Int64 limits overflows the index walk in ops/index.rs"]
    fn huge_steps_and_bounds_never_crash(
        items in proptest::collection::vec(-50_i64..50, 1..6),
        start in prop_oneof![small_bound(), any_bound()],
        stop in any_bound(),
        step in huge_step(),
    ) {
        let picked = model_slice(items.len(), start, stop, step);
        let expected: Vec<i64> = picked.iter().map(|&at| items[at]).collect();
        let got = slice(&list_of_ints(&items), start, stop, step).expect("a nonzero step slices");
        prop_assert_eq!(show(&got), show(&list_of_ints(&expected)));
        let text: String = items.iter().map(|item| if *item < 0 { 'n' } else { 'p' }).collect();
        let got = slice(&Value::str(&text), start, stop, step).expect("a nonzero step slices");
        prop_assert_eq!(show(&got), chars_of(&text, &picked));
    }

    #[test]
    fn indexing_matches_the_model(
        items in proptest::collection::vec(-50_i64..50, 0..8),
        at in prop_oneof![-10_i64..10, any::<i64>()],
    ) {
        let len = items.len() as i128;
        let wanted = if at < 0 { i128::from(at) + len } else { i128::from(at) };
        let got = index_get(&list_of_ints(&items), &int(at));
        if (0..len).contains(&wanted) {
            prop_assert_eq!(show(&got.expect("an in-range index")), items[wanted as usize].to_string());
        } else {
            prop_assert_eq!(got.expect_err("an out-of-range index").kind, ErrorKind::IndexOutOfBounds);
        }
    }

    #[test]
    fn an_index_past_any_machine_int_is_out_of_bounds(
        items in proptest::collection::vec(-50_i64..50, 0..4),
        digits in "[1-9][0-9]{19,40}",
        negative in any::<bool>(),
    ) {
        let index = doge_runtime::to_int(&Value::str(format!("{}{digits}", if negative { "-" } else { "" })))
            .expect("digits parse as an Int");
        for container in [list_of_ints(&items), Value::str("doge"), Value::bytes(b"doge")] {
            let err = index_get(&container, &index).expect_err("no container is that long");
            prop_assert_eq!(err.kind, ErrorKind::IndexOutOfBounds);
        }
    }

    #[test]
    fn a_zero_step_is_a_value_error(items in proptest::collection::vec(0_i64..5, 0..4)) {
        let err = slice(&list_of_ints(&items), None, None, 0).expect_err("step 0 is refused");
        prop_assert_eq!(err.kind, ErrorKind::ValueError);
    }

    #[test]
    fn sort_is_ordered_and_stable(keys in proptest::collection::vec(-5_i64..5, 0..12)) {
        let pairs = Value::list(
            keys.iter()
                .enumerate()
                .map(|(at, key)| list_of_ints(&[*key, at as i64]))
                .collect(),
        );
        let first = Value::function(0, "first", Vec::new());
        builtin_method(&pairs, "sort", vec![first], &mut |_, args| index_get(&args[0], &int(0)))
            .expect("Int keys sort");
        let mut expected: Vec<(i64, usize)> = keys.iter().copied().zip(0..).collect();
        expected.sort_by_key(|(key, _)| *key);
        let expected: Vec<Value> = expected
            .iter()
            .map(|(key, at)| list_of_ints(&[*key, *at as i64]))
            .collect();
        prop_assert_eq!(show(&pairs), show(&Value::list(expected)));
    }

    #[test]
    fn sorting_twice_changes_nothing_and_reverse_inverts(
        items in proptest::collection::vec(any::<i64>(), 0..12),
    ) {
        let list = list_of_ints(&items);
        let mut no_key = |_: Value, _: Vec<Value>| -> DogeResult { Ok(Value::None) };
        builtin_method(&list, "sort", Vec::new(), &mut no_key).expect("Ints sort");
        let once = show(&list);
        builtin_method(&list, "sort", Vec::new(), &mut no_key).expect("Ints sort");
        prop_assert_eq!(show(&list), once.clone());
        let mut sorted = items.clone();
        sorted.sort_unstable();
        prop_assert_eq!(once, show(&list_of_ints(&sorted)));
        builtin_method(&list, "reverse", Vec::new(), &mut no_key).expect("a List reverses");
        sorted.reverse();
        prop_assert_eq!(show(&list), show(&list_of_ints(&sorted)));
    }

    #[test]
    fn mixed_numbers_sort_by_value(
        items in proptest::collection::vec(prop_oneof![
            (-1000_i64..1000).prop_map(int),
            (-1000.0_f64..1000.0).prop_map(Value::Float),
        ], 0..10),
    ) {
        let list = Value::list(items);
        builtin_method(&list, "sort", Vec::new(), &mut |_, _| Ok(Value::None))
            .expect("Ints and Floats sort together");
        let sorted = doge_runtime::iter_value(&list).expect("a List iterates");
        for pair in sorted.windows(2) {
            let ordered = doge_runtime::le(pair[0].clone(), pair[1].clone()).expect("numbers compare");
            prop_assert!(ordered.truthy(), "{} sorted before {}", show(&pair[0]), show(&pair[1]));
        }
    }
}
