//! Syntax slips with one likely fix: each E0201 says what to write instead.

use super::*;

fn hint(source: &str) -> String {
    let err = parse_err(&format!("{source}\nwow\n"));
    assert_eq!(err.code, codes::UNEXPECTED_TOKEN, "{source}");
    err.hint.clone().unwrap_or_default()
}

fn fix(source: &str) -> (u32, u32, String) {
    let err = parse_err(&format!("{source}\nwow\n"));
    let fix = err
        .suggestion
        .clone()
        .unwrap_or_else(|| panic!("{source}: no fix"));
    (fix.span.col, fix.span.end_col, fix.replacement)
}

#[test]
fn two_values_with_nothing_between_them_say_what_joins_them() {
    assert!(hint("bark 1, 2").starts_with("bark prints one value"));
    assert!(hint("such f:\n    return 1, 2\nwow").starts_with("return gives back one value"));
    assert_eq!(fix("bark [1 2]"), (8, 9, ", ".to_string()));
    assert_eq!(fix("bark f(1 2)"), (9, 10, ", ".to_string()));
    assert!(hint("bark {\"a\" 1}").contains("a key from its value with :"));
    assert!(hint("bark \"a\" \"b\"").contains("join it with +"));
    assert!(hint("bark 1 2").contains("operator"));
}

#[test]
fn another_language_spelling_gets_the_doge_one() {
    assert_eq!(fix("if x is none:\n    bark 1"), (6, 8, "==".to_string()));
    assert_eq!(fix("bark x is not none"), (8, 14, "!=".to_string()));
    assert_eq!(fix("such f = lambda q: q"), (10, 16, "much".to_string()));
    assert_eq!(fix("bark f(*xs)"), (8, 9, "many ".to_string()));
    assert!(hint("bark f(**kw)").contains("by name"));
    assert!(hint("bark [*xs]").contains("+"));
}

#[test]
fn a_missing_name_says_where_it_goes() {
    assert!(hint("such = 3").contains("such total = 3"));
    assert!(hint("bark x.").contains("after the ."));
}
