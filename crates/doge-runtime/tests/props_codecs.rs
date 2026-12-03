//! Serializer round-trips: `json` and `dson` emit what they parse back to an
//! equal value, and `nap.stamp`/`nap.parse` invert each other over the years
//! STDLIB.md promises.

mod props;

use doge_runtime::{
    dson_emit, dson_parse, json_emit, json_parse, nap_parse, nap_stamp, values_equal, ErrorKind,
    Value,
};
use props::{big, int, show};
use proptest::prelude::*;

/// The first and last second `nap.stamp` writes (years 0000 and 9999).
const FIRST_STAMP: i64 = -62_167_219_200;
const LAST_STAMP: i64 = 253_402_300_799;

/// The values with a JSON form: Dict, List, Str, Int, finite Float, Bool, none.
fn serializable() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::None),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(int),
        "-?[1-9][0-9]{18,40}".prop_map(|digits| big(&digits)),
        any::<f64>()
            .prop_filter("finite", |f| f.is_finite())
            .prop_map(Value::Float),
        any::<String>().prop_map(Value::str),
    ];
    leaf.prop_recursive(4, 32, 6, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..6).prop_map(Value::list),
            proptest::collection::vec((any::<String>(), inner), 0..6).prop_map(|pairs| {
                let pairs = pairs.into_iter().map(|(k, v)| (Value::str(k), v)).collect();
                Value::dict_from_pairs(pairs).expect("Str keys make a Dict")
            }),
        ]
    })
}

proptest! {
    #![proptest_config(props::config())]

    #[test]
    fn json_round_trips(value in serializable()) {
        let emitted = json_emit(&value).expect("a serializable value emits");
        let back = json_parse(&emitted, &Value::None).expect("emitted JSON parses");
        prop_assert!(values_equal(&back, &value), "{} came back as {}", show(&emitted), show(&back));
        let again = json_emit(&back).expect("a parsed value emits");
        prop_assert_eq!(show(&again), show(&emitted));
    }

    #[test]
    fn dson_round_trips(value in serializable()) {
        let emitted = dson_emit(&value).expect("a serializable value emits");
        let back = dson_parse(&emitted).expect("emitted DSON parses");
        prop_assert!(values_equal(&back, &value), "{} came back as {}", show(&emitted), show(&back));
        let again = dson_emit(&back).expect("a parsed value emits");
        prop_assert_eq!(show(&again), show(&emitted));
    }

    #[test]
    fn json_and_dson_agree(value in serializable()) {
        let via_json = json_parse(&json_emit(&value).expect("emits"), &Value::None).expect("parses");
        let via_dson = dson_parse(&dson_emit(&value).expect("emits")).expect("parses");
        prop_assert!(values_equal(&via_json, &via_dson));
    }

    #[test]
    fn json_parse_never_crashes(input in any::<String>()) {
        if let Ok(value) = json_parse(&Value::str(&input), &Value::None) {
            let emitted = json_emit(&value);
            prop_assert!(emitted.is_ok() || emitted.is_err_and(|err| err.kind == ErrorKind::ValueError));
        }
    }

    #[test]
    fn nap_stamp_and_parse_invert(secs in FIRST_STAMP..=LAST_STAMP) {
        let stamp = nap_stamp(&int(secs), &Value::None).expect("a stamp inside 0000-9999");
        let back = nap_parse(&stamp).expect("nap.parse reads nap.stamp");
        prop_assert!(values_equal(&back, &int(secs)), "{} parsed as {}", show(&stamp), show(&back));
    }

    #[test]
    fn nap_stamp_refuses_years_outside_0000_to_9999(
        secs in prop_oneof![i64::MIN / 2..FIRST_STAMP, LAST_STAMP + 1..i64::MAX / 2],
    ) {
        let err = nap_stamp(&int(secs), &Value::None).expect_err("outside the four-digit years");
        prop_assert_eq!(err.kind, ErrorKind::ValueError);
    }

    #[test]
    fn nap_stamp_floors_fractional_seconds(secs in FIRST_STAMP..LAST_STAMP, fraction in 0.0_f64..1.0) {
        let at = secs as f64 + fraction;
        prop_assume!(at.floor() == secs as f64);
        let stamp = nap_stamp(&Value::Float(at), &Value::None).expect("inside 0000-9999");
        let whole = nap_stamp(&int(secs), &Value::None).expect("inside 0000-9999");
        prop_assert_eq!(show(&stamp), show(&whole));
    }
}
