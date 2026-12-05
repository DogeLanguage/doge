use super::gen;

#[test]
fn and_or_short_circuit_shape() {
    let and = gen("such a = true\nsuch b = false\nbark a and b\nwow\n");
    assert!(and.contains(
            "{ let l = global_get(&env.v_a, \"a\")?; if !l.truthy() { Value::Bool(false) } else { Value::Bool((global_get(&env.v_b, \"b\")?).truthy()) } }"
        ));
    let or = gen("such a = true\nsuch b = false\nbark a or b\nwow\n");
    assert!(or.contains(
            "{ let l = global_get(&env.v_a, \"a\")?; if l.truthy() { Value::Bool(true) } else { Value::Bool((global_get(&env.v_b, \"b\")?).truthy()) } }"
        ));
}

#[test]
fn rust_keyword_idents_are_mangled() {
    // `match` is a Rust keyword; the `v_` prefix keeps the generated code legal.
    let out = gen("such match = 1\nbark match\nwow\n");
    assert!(out.contains("    v_match: Option<Value>,\n"));
    assert!(out.contains("env.v_match = Some(Value::int(1i64));"));
}

#[test]
fn string_escapes_survive() {
    let out = gen("such s = \"a\\\"b\\nc\"\nwow\n");
    assert!(out.contains("static STRS: [&str; 1] = [\n    \"a\\\"b\\nc\",\n];"));

    // Control chars from \r, \0 and a \u{…} scalar are re-escaped, never emitted raw.
    let out = gen("such s = \"x\\r\\0\\u{1b}\"\nwow\n");
    assert!(out.contains("    \"x\\r\\u{0}\\u{1b}\",\n"));
    // A printable \u{…} scalar stays raw UTF-8 in the Rust literal.
    let out = gen("such s = \"\\u{1f436}\"\nwow\n");
    assert!(out.contains("    \"🐶\",\n"));
}

#[test]
fn interpolation_emits_an_interp_call() {
    let out = gen("such name = \"kabosu\"\nbark \"hi {name}, {1 + 1}\"\nwow\n");
    assert!(out.contains("interp(&["));
    assert!(out.contains("    \"hi \",\n"));
    assert!(out.contains("str_const(1)"));
    assert!(out.contains("add("));
}

#[test]
fn interpolation_literal_escapes_survive() {
    // A literal `"` inside the interpolated text must stay escaped in the
    // generated Rust string literal.
    let out = gen("bark \"a \\\" {1}\"\nwow\n");
    assert!(out.contains("    \"a \\\" \",\n"));
}

#[test]
fn literals_are_built_once_from_a_constant_pool() {
    let out = gen(
        "for i in range(3):\n    bark \"wow\" + \"wow\"\n    bark 123456789012345678901234567890\nwow\n",
    );
    assert!(
        out.contains("static STRS: [&str; 1] = [\n    \"wow\",\n];"),
        "{out}"
    );
    assert!(
        out.contains("add(&str_const(0), &str_const(0), &mut NoHooks)"),
        "{out}"
    );
    assert!(out.contains("static INTS: [&str; 1] = [\n    \"123456789012345678901234567890\",\n];"));
    assert!(out.contains("bark(&int_const(0), &mut NoHooks)"), "{out}");
    assert_eq!(
        out.matches("Value::str(").count(),
        1,
        "only the pool builds a Str"
    );
    assert_eq!(
        out.matches("Value::int_lit(").count(),
        1,
        "only the pool parses an Int"
    );
}
