use super::gen;

#[test]
fn builtin_arity_error_is_precise() {
    let err = gen("bark len(1, 2, 3)\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very args. much wrong.");
    assert_eq!(err.message, "len takes 1 argument, got 3");
    assert_eq!(err.hint.as_deref(), Some("len(thing)"));

    let range_err = gen("bark range(1, 2, 3)\nwow\n").unwrap_err();
    assert_eq!(range_err.message, "range takes 1 or 2 arguments, got 3");
}

#[test]
fn function_arity_error_is_precise() {
    let err = gen("such add2 much a, b:\n    return a + b\nwow\nbark add2(1)\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very args. much wrong.");
    assert_eq!(err.message, "add2 takes 2 arguments, got 1");
    assert_eq!(err.hint.as_deref(), Some("add2(a, b)"));
}

#[test]
fn default_is_filled_at_a_direct_call() {
    let out = gen("such greet much name, mood = \"happy\":\n    return name\nwow\nbark greet(\"kabosu\")\nwow\n")
        .unwrap();
    assert!(out.contains("f_greet(Value::str(\"kabosu\"), Value::str(\"happy\"), &mut *env)"));
}

#[test]
fn variadic_packs_the_surplus_into_a_list() {
    let out = gen(
        "such party much host, many rest:\n    return host\nwow\nparty(\"a\", \"b\", \"c\")\nwow\n",
    )
    .unwrap();
    assert!(out.contains(
        "f_party(Value::str(\"a\"), Value::list(vec![Value::str(\"b\"), Value::str(\"c\")]), &mut *env)"
    ));
}

#[test]
fn keyword_args_bind_by_name_with_ordered_temporaries() {
    let out = gen("such f much a, b, c:\n    return a\nwow\nf(1, c = 3, b = 2)\nwow\n").unwrap();
    // Provided arguments evaluate left-to-right into temporaries, then fill their
    // slots in binding order (a, b, c) → temp for `c` lands in the third slot.
    assert!(out.contains("let __a0 = Value::int(1i64); "));
    assert!(out.contains("let __a1 = Value::int(3i64); "));
    assert!(out.contains("let __a2 = Value::int(2i64); "));
    assert!(out.contains("f_f(__a0, __a2, __a1, &mut *env)"));
}

#[test]
fn range_arity_error_reports_the_accepted_span() {
    let err =
        gen("such greet much name, mood = \"happy\":\n    return name\nwow\nbark greet()\nwow\n")
            .unwrap_err();
    assert_eq!(err.headline, "very args. much wrong.");
    assert_eq!(err.message, "greet takes 1 to 2 arguments, got 0");
}

#[test]
fn variadic_arity_error_says_at_least() {
    let err =
        gen("such party much host, many rest:\n    return host\nwow\nparty()\nwow\n").unwrap_err();
    assert_eq!(err.message, "party takes at least 1 argument, got 0");
}

#[test]
fn unknown_keyword_argument_is_an_error() {
    let err =
        gen("such greet much name:\n    return name\nwow\ngreet(mood = 1)\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very keyword. much unknown.");
}

#[test]
fn keyword_argument_on_a_method_is_rejected() {
    let src = "many Shibe:\n    such speak much mood:\n        return mood\n    wow\nwow\nsuch k = Shibe()\nk.speak(mood = 1)\nwow\n";
    let err = gen(src).unwrap_err();
    assert_eq!(err.headline, "very keyword. much dynamic.");
}

#[test]
fn dispatcher_arm_fills_defaults_and_packs_variadic() {
    // Called through a value, so the arm — not the call site — fills the default.
    let out = gen("such greet much name, mood = \"happy\":\n    return name\nwow\nsuch g = greet\nbark g(\"kabosu\")\nwow\n")
        .unwrap();
    assert!(out.contains("if args.len() < 1 { return Err(function_arity_error(\"greet\", 1usize, Some(2usize), args.len())); }"));
    assert!(out.contains("if args.len() < 2 { args.push(Value::str(\"happy\")); }"));
}

#[test]
fn range_one_and_two_args() {
    let one = gen("for i in range(3):\n    bark i\nwow\n").unwrap();
    assert!(one.contains("range(&Value::int(0i64), &Value::int(3i64))?"));
    let two = gen("for i in range(2, 5):\n    bark i\nwow\n").unwrap();
    assert!(two.contains("range(&Value::int(2i64), &Value::int(5i64))?"));
}

#[test]
fn function_as_value_constructs_a_function_value() {
    let out = gen("such greet:\n    bark 1\nwow\nsuch g = greet\nwow\n").unwrap();
    assert!(out.contains("env.v_g = Value::function(0u32, \"greet\", vec![]);"));
}

#[test]
fn builtin_as_value_constructs_a_function_value() {
    let out = gen("bark len\nwow\n").unwrap();
    assert!(out.contains("Value::function(0u32, \"len\", vec![])"));
}

#[test]
fn indirect_call_goes_through_the_dispatcher() {
    let out = gen("such x = 1\nx()\nwow\n").unwrap();
    // Every indirect call goes through the `call_value` shim, which routes a
    // bound method to `call_method` and everything else to `call_function`.
    assert!(out.contains("call_value(env.v_x.clone(), vec![], &mut *env)?"));
    assert!(out.contains("fn call_value(callee: Value"));
    assert!(out.contains("fn call_function(f: &FunctionData"));
}

#[test]
fn nested_funcdef_becomes_a_closure() {
    let out = gen("such outer:\n    such inner:\n        bark 1\n    wow\nwow\nwow\n").unwrap();
    // The nested name is a hoisted cell, set to a closure value; the closure
    // body is emitted as a `c_`/`cb_` pair.
    assert!(out.contains("let v_inner: Cell = Rc::new(RefCell::new(Value::None));"));
    assert!(out.contains("cell_set(&v_inner, Value::function(1u32, \"inner\", vec![]));"));
    assert!(out.contains("fn c_1(env: &mut Env)"));
    assert!(out.contains("fn cb_1(env: &mut Env)"));
}

#[test]
fn closure_captures_an_enclosing_variable() {
    // `bump` reads and writes `count`, which becomes a shared cell in `outer`.
    let out = gen(
            "such outer:\n    such count = 0\n    such bump:\n        very count = count + 1\n        return count\n    wow\n    return bump()\nwow\nwow\n",
        )
        .unwrap();
    assert!(out.contains("let v_count: Cell = Rc::new(RefCell::new(Value::None));"));
    // The closure receives `count` as a leading cell parameter.
    assert!(out.contains("fn cb_1(v_count: Cell, env: &mut Env)"));
    assert!(out.contains("cell_set(&v_count, add(cell_get(&v_count), Value::int(1i64))?);"));
    // Construction threads the shared cell into the function value.
    assert!(
        out.contains("cell_set(&v_bump, Value::function(1u32, \"bump\", vec![v_count.clone()]));")
    );
}

#[test]
fn direct_nested_call_keeps_compile_time_arity() {
    let err = gen(
            "such outer:\n    such add2 much a, b:\n        return a + b\n    wow\n    return add2(1)\nwow\nwow\n",
        )
        .unwrap_err();
    assert_eq!(err.headline, "very args. much wrong.");
    assert_eq!(err.message, "add2 takes 2 arguments, got 1");
}

#[test]
fn reassigning_a_nested_function_is_an_error() {
    let err = gen(
        "such outer:\n    such inner:\n        bark 1\n    wow\n    very inner = 5\nwow\nwow\n",
    )
    .unwrap_err();
    assert_eq!(err.headline, "very function. much fixed.");
}

#[test]
fn assign_to_function_name_is_an_error() {
    let err = gen("such greet:\n    bark 1\nwow\nvery greet = 5\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very function. much fixed.");
}

#[test]
fn no_dispatcher_without_objects() {
    let out = gen("bark 1\nwow\n").unwrap();
    assert!(!out.contains("fn call_method"));
}

#[test]
fn a_method_call_without_objects_still_emits_call_value_for_sort_keys() {
    let out = gen("such xs = [2, 1]\nxs.sort()\nwow\n").unwrap();
    assert!(out.contains("fn call_method(recv: Value"));
    assert!(out.contains("fn call_function(f: &FunctionData"));
    assert!(out.contains("fn call_value(callee: Value"));
}
