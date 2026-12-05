use super::*;
use crate::error::ErrorKind;
use crate::ops::values_equal;

fn parse(text: &str) -> DogeResult {
    dson_parse(&Value::str(text))
}

fn emit_str(v: &Value) -> String {
    match dson_emit(v).unwrap() {
        Value::Str(s) => s.to_string(),
        other => panic!("expected a Str, got {other:?}"),
    }
}

#[test]
fn literals_map_to_doge_values() {
    assert!(matches!(parse("yes").unwrap(), Value::Bool(true)));
    assert!(matches!(parse("no").unwrap(), Value::Bool(false)));
    assert!(matches!(parse("empty").unwrap(), Value::None));
}

#[test]
fn numbers_are_octal() {
    assert!(values_equal(&parse("17620").unwrap(), &Value::int(8080)));
    assert!(values_equal(&parse("-12").unwrap(), &Value::int(-10)));
    // 4very2 = 4 * 8^2 = 256.
    assert!(matches!(parse("4very2").unwrap(), Value::Float(x) if x == 256.0));
    // 1very-1 = 1 * 8^-1 = 0.125.
    assert!(matches!(parse("1very-1").unwrap(), Value::Float(x) if x == 0.125));
}

#[test]
fn octal_fractions_round_trip() {
    // 0.5 == 4/8 == octal 0.4; a plain integer emits without a point.
    assert!(matches!(parse("0.4").unwrap(), Value::Float(x) if x == 0.5));
    assert_eq!(emit_str(&Value::Float(0.5)), "0.4");
    assert_eq!(emit_str(&Value::Float(2.5)), "2.4");
    assert_eq!(emit_str(&Value::int(8080)), "17620");
}

#[test]
fn a_whole_float_keeps_its_point_so_it_stays_a_float() {
    assert_eq!(emit_str(&Value::Float(3.0)), "3.0");
    assert!(matches!(parse("3.0").unwrap(), Value::Float(x) if x == 3.0));
}

#[test]
fn all_pair_separators_and_array_joiners_are_accepted() {
    let d = parse("such \"a\" is 1, \"b\" is 2. \"c\" is 3! \"d\" is 4? \"e\" is 5 wow").unwrap();
    assert_eq!(
        emit_str(&d),
        "such \"a\" is 1, \"b\" is 2, \"c\" is 3, \"d\" is 4, \"e\" is 5 wow"
    );
    let a = parse("so 1 and 2 also 3 many").unwrap();
    assert_eq!(emit_str(&a), "so 1 and 2 and 3 many");
}

#[test]
fn empty_containers_round_trip() {
    assert_eq!(emit_str(&parse("such wow").unwrap()), "such wow");
    assert_eq!(emit_str(&parse("so many").unwrap()), "so many");
}

#[test]
fn nested_structure_round_trips() {
    let src = "such \"name\" is \"kabosu\", \"tags\" is so \"doge\" and \"shibe\" many, \"good\" is yes wow";
    assert_eq!(emit_str(&parse(src).unwrap()), src);
}

#[test]
fn six_octal_digit_unicode_escape_decodes() {
    // U+1F415 DOG == octal 372025.
    assert!(matches!(parse("\"\\u372025\"").unwrap(), Value::Str(s) if &*s == "🐕"));
}

#[test]
fn a_non_octal_digit_is_a_catchable_error() {
    assert_eq!(parse("18").unwrap_err().kind, ErrorKind::ValueError);
}

#[test]
fn trailing_garbage_is_a_catchable_error() {
    assert_eq!(
        parse("so 1 many wow").unwrap_err().kind,
        ErrorKind::ValueError
    );
}

#[test]
fn deep_nesting_is_a_catchable_error_not_a_stack_overflow() {
    let deep = "so ".repeat(MAX_DEPTH + 5);
    assert_eq!(parse(&deep).unwrap_err().kind, ErrorKind::ValueError);
}

#[test]
fn a_non_finite_float_cannot_be_emitted() {
    assert_eq!(
        dson_emit(&Value::Float(f64::INFINITY)).unwrap_err().kind,
        ErrorKind::ValueError
    );
}

#[test]
fn an_unsupported_type_is_a_catchable_type_error() {
    let sock = Value::function(0, "f", vec![]);
    assert_eq!(dson_emit(&sock).unwrap_err().kind, ErrorKind::TypeError);
}

#[test]
fn a_non_str_argument_to_parse_is_a_type_error() {
    assert_eq!(
        dson_parse(&Value::int(1)).unwrap_err().kind,
        ErrorKind::TypeError
    );
}

fn float(text: &str) -> f64 {
    match parse(text).unwrap() {
        Value::Float(x) => x,
        other => panic!("expected a Float, got {other:?}"),
    }
}

#[test]
fn a_number_past_the_largest_float_is_an_overflow_never_infinity() {
    for text in [
        "1very77777777777",
        "-1very77777777777",
        "1very7777777777777777777777777777",
        "so 1 and 1very777 many",
    ] {
        let err = parse(text).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow, "{text}");
    }
    let err = parse("so 1 and 1very777 many").unwrap_err();
    assert_eq!(
        err.message,
        "dson.parse: the number 1very777 at offset 9 is past the largest Float (about 1.8e308)"
    );
    assert_eq!(err.hint(), Some("store it as a DSON string instead"));
    assert_eq!(float("1very-77777777777"), 0.0);
    assert_eq!(float("-1very-77777777777"), 0.0);
}

#[test]
fn a_zero_mantissa_stays_zero_whatever_the_exponent() {
    assert_eq!(float("0very777"), 0.0);
    assert_eq!(float("0.0very77777777777"), 0.0);
    assert!(float("-0very777").is_sign_negative());
}

#[test]
fn long_digit_runs_scale_exactly_instead_of_becoming_nan() {
    let ones = format!("1{}very-620", "0".repeat(400));
    assert_eq!(float(&ones), 1.0);
    let tiny = format!("0.{}1very620", "0".repeat(399));
    assert_eq!(float(&tiny), 1.0);
    let long_fraction = format!("0.{}", "4".repeat(400));
    assert!((float(&long_fraction) - 4.0 / 7.0).abs() < 1e-15);
}

#[test]
fn every_emitted_float_parses_back_exactly() {
    for x in [
        0.1,
        -123456.789,
        1e300,
        1e-300,
        f64::MAX,
        f64::MIN_POSITIVE,
        5e-324,
    ] {
        let back = float(&emit_str(&Value::Float(x)));
        assert_eq!(back.to_bits(), x.to_bits(), "{x}");
    }
}

#[test]
fn error_offsets_count_characters_not_bytes() {
    let err = dson_parse(&Value::str("so \"héllo\" and bork many")).unwrap_err();
    assert_eq!(
        err.message,
        "dson.parse: much invalid. unexpected word 'bork' at offset 15"
    );
    let err = dson_parse(&Value::str("so \"日本\" and")).unwrap_err();
    assert_eq!(
        err.message,
        "dson.parse: much invalid. expected a value at offset 11"
    );
}

#[test]
fn negative_zero_keeps_its_sign_through_emit_and_parse() {
    let text = emit_str(&Value::Float(-0.0));
    assert_eq!(text, "-0.0");
    assert!(float(&text).is_sign_negative());
    assert_eq!(emit_str(&Value::Float(0.0)), "0.0");
}
