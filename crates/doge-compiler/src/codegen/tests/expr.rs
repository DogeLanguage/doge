use super::gen;

#[test]
fn and_or_short_circuit_shape() {
    let and = gen("such a = true\nsuch b = false\nbark a and b\nwow\n").unwrap();
    assert!(and.contains(
            "{ let l = env.v_a.clone(); if !l.truthy() { Value::Bool(false) } else { Value::Bool((env.v_b.clone()).truthy()) } }"
        ));
    let or = gen("such a = true\nsuch b = false\nbark a or b\nwow\n").unwrap();
    assert!(or.contains(
            "{ let l = env.v_a.clone(); if l.truthy() { Value::Bool(true) } else { Value::Bool((env.v_b.clone()).truthy()) } }"
        ));
}

#[test]
fn rust_keyword_idents_are_mangled() {
    // `match` is a Rust keyword; the `v_` prefix keeps the generated code legal.
    let out = gen("such match = 1\nbark match\nwow\n").unwrap();
    assert!(out.contains("    v_match: Value,\n"));
    assert!(out.contains("env.v_match = Value::int(1i64);"));
}

#[test]
fn string_escapes_survive() {
    let out = gen("such s = \"a\\\"b\\nc\"\nwow\n").unwrap();
    assert!(out.contains("Value::str(\"a\\\"b\\nc\")"));

    // Control chars from \r, \0 and a \u{…} scalar are re-escaped, never emitted raw.
    let out = gen("such s = \"x\\r\\0\\u{1b}\"\nwow\n").unwrap();
    assert!(out.contains("Value::str(\"x\\r\\u{0}\\u{1b}\")"));
    // A printable \u{…} scalar stays raw UTF-8 in the Rust literal.
    let out = gen("such s = \"\\u{1f436}\"\nwow\n").unwrap();
    assert!(out.contains("Value::str(\"🐶\")"));
}

#[test]
fn interpolation_emits_an_interp_call() {
    let out = gen("such name = \"kabosu\"\nbark \"hi {name}, {1 + 1}\"\nwow\n").unwrap();
    assert!(out.contains("interp(&["));
    assert!(out.contains("Value::str(\"hi \")"));
    assert!(out.contains("add("));
}

#[test]
fn interpolation_literal_escapes_survive() {
    // A literal `"` inside the interpolated text must stay escaped in the
    // generated Rust string literal.
    let out = gen("bark \"a \\\" {1}\"\nwow\n").unwrap();
    assert!(out.contains("Value::str(\"a \\\" \")"));
}
