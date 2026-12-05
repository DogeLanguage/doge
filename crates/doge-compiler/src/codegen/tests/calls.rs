use super::{call_shape, gen};

#[test]
fn default_is_filled_at_a_direct_call() {
    let out = gen("such greet much name, mood = \"happy\":\n    return name\nwow\nbark greet(\"kabosu\")\nwow\n");
    assert!(out.contains("f_greet(str_const(0), str_const(1), &mut *env)"));
}

#[test]
fn variadic_packs_the_surplus_into_a_list() {
    let out = gen(
        "such party much host, many rest:\n    return host\nwow\nparty(\"a\", \"b\", \"c\")\nwow\n",
    );
    assert!(out.contains(
        "f_party(str_const(0), Value::list(Vec::from([str_const(1), str_const(2)])), &mut *env)"
    ));
}

#[test]
fn keyword_args_bind_by_name_with_ordered_temporaries() {
    let out = gen("such f much a, b, c:\n    return a\nwow\nf(1, c = 3, b = 2)\nwow\n");
    // Provided arguments evaluate left-to-right into temporaries, then fill their
    // slots in binding order (a, b, c) → temp for `c` lands in the third slot.
    assert!(out.contains("let __a0 = Value::int(1i64); "));
    assert!(out.contains("let __a1 = Value::int(3i64); "));
    assert!(out.contains("let __a2 = Value::int(2i64); "));
    assert!(out.contains("f_f(__a0, __a2, __a1, &mut *env)"));
}

#[test]
fn dispatcher_arm_fills_defaults_and_packs_variadic() {
    // Called through a value, so the arm, not the call site, fills the default.
    let out = gen("such greet much name, mood = \"happy\":\n    return name\nwow\nsuch g = greet\nbark g(\"kabosu\")\nwow\n");
    assert!(out.contains(
        "let [b0, b1] = bind_args(\"greet\", args, &[\"name\", \"mood\"], &[|| Ok(str_const(1))], None)?;"
    ));
    assert!(out.contains("f_greet(b0, b1, env)"));
}

#[test]
fn range_one_two_and_three_args() {
    let one = gen("for i in range(3):\n    bark i\nwow\n");
    assert!(one.contains("range(&Value::int(0i64), &Value::int(3i64), &Value::int(1i64))?"));
    let two = gen("for i in range(2, 5):\n    bark i\nwow\n");
    assert!(two.contains("range(&Value::int(2i64), &Value::int(5i64), &Value::int(1i64))?"));
    let three = gen("for i in range(9, 0, -3):\n    bark i\nwow\n");
    assert!(three.contains("range(&Value::int(9i64), &Value::int(0i64), &"));
}

#[test]
fn builtin_keywords_bind_in_written_order_and_an_engine_builtin_gets_dispatch() {
    let out = gen("such xs = [2, 1]\nbark sorted(xs, reverse = true)\nwow\n");
    assert!(out.contains(
        "{ let __a0 = global_get(&env.v_xs, \"xs\")?; let __a1 = Value::Bool(true); \
         sorted(&__a0, &Value::None, &__a1, &mut DISPATCH.engine(&mut *env))"
    ));
    assert!(out.contains("static DISPATCH"));
    let out = gen("bark enumerate(\"ab\", start = 1)\nwow\n");
    assert!(out.contains("enumerate(&__a0, &__a1)"));
    assert!(!out.contains("DISPATCH"));
}

#[test]
fn zip_passes_its_arguments_as_one_slice() {
    let out = gen("bark zip([1], [2])\nwow\n");
    assert!(out.contains("zip(&[Value::list("));
}

#[test]
fn function_as_value_constructs_a_function_value() {
    let out = gen("such greet:\n    bark 1\nwow\nsuch g = greet\nwow\n");
    assert!(out.contains("env.v_g = Some(Value::function(0u32, \"greet\", Vec::new()));"));
}

#[test]
fn builtin_as_value_constructs_a_function_value() {
    let out = gen("bark len\nwow\n");
    assert!(out.contains("Value::function(0u32, \"len\", Vec::new())"));
}

#[test]
fn builtin_called_as_a_value_is_one_call_native() {
    let out = gen("such r = range\nbark r(3)\nwow\n");
    let range = call_shape(crate::builtins::builtin("range").unwrap().hint);
    assert!(out.contains(&format!("call_native(\"range\", &Signature {{ names: &[\"start\", \"stop\", \"step\"], required: 1, positional_only: 3, rest: None, {range} }}, args, natives::range)")));
    let out = gen("such s = sorted\nbark s([2, 1])\nwow\n");
    let sorted = call_shape(crate::builtins::builtin("sorted").unwrap().hint);
    assert!(out.contains(&format!(
        "call_native(\"sorted\", &Signature {{ names: &[\"items\", \"key\", \"reverse\"], required: 1, positional_only: 1, rest: None, {sorted} }}, args, |a| natives::sorted(a, &mut DISPATCH.engine(&mut *env)))"
    )));
}

#[test]
fn indirect_call_goes_through_the_dispatcher() {
    let out = gen("such x = 1\nx()\nwow\n");
    assert!(out.contains("call_value(global_get(&env.v_x, \"x\")?, Vec::new(), &mut *env)?"));
    assert!(out.contains("    DISPATCH.call_value(callee, args.into(), env)\n"));
    assert!(!out.contains("fn call_method"));
}

#[test]
fn nested_funcdef_becomes_a_closure() {
    let out = gen("such outer:\n    such inner:\n        bark 1\n    wow\nwow\nwow\n");
    // The nested name is a hoisted cell, set to a closure value; the closure
    // body is emitted as a `c_`/`cb_` pair.
    assert!(out.contains("let mut v_inner: Cell = new_cell(Value::None);"));
    assert!(out.contains("cell_set(&v_inner, Value::function(1u32, \"inner\", Vec::new()));"));
    assert!(out.contains("fn c_1(env: &mut Env)"));
    assert!(out.contains("fn cb_1(env: &mut Env)"));
}

#[test]
fn closure_captures_an_enclosing_variable() {
    // `bump` reads and writes `count`, which becomes a shared cell in `outer`.
    let out = gen(
            "such outer:\n    such count = 0\n    such bump:\n        very count = count + 1\n        return count\n    wow\n    return bump()\nwow\nwow\n",
        );
    assert!(out.contains("let mut v_count: Cell = new_cell(Value::None);"));
    // The closure receives `count` as a leading cell parameter.
    assert!(out.contains("fn cb_1(v_count: Cell, env: &mut Env)"));
    assert!(out.contains("let old0 = cell_get(&v_count); let tail0 = Value::int(1i64); add_assign(&mut v_count.borrow_mut(), old0, &tail0)?;"));
    // Construction threads the shared cell into the function value.
    assert!(out.contains(
        "cell_set(&v_bump, Value::function(1u32, \"bump\", Vec::from([v_count.clone()])));"
    ));
}

#[test]
fn a_closure_arm_threads_its_captured_cells_first() {
    let out = gen(
        "such make:\n    such count = 0\n    such bump much by:\n        very count = count + by\n        return count\n    wow\n    return bump\nwow\nsuch c = make()\nc(2)\nwow\n",
    );
    assert!(out.contains("fn fa_1(f: &FunctionData, args: CallArgs, env: &mut Env)"));
    assert!(out.contains("    c_1(f.captures[0].clone(), b0, env)\n"));
}

#[test]
fn no_dispatch_without_calls_through_names_or_values() {
    let out = gen("bark 1\nwow\n");
    assert!(!out.contains("DISPATCH"));
}

#[test]
fn a_sort_key_reaches_its_arm_through_the_dispatch_table() {
    let out = gen("such key much x:\n    return x\nwow\nsuch xs = [2, 1]\nxs.sort(key)\nwow\n");
    assert!(out.contains("    DISPATCH.call_member((recv, name), member, args.into(), env)\n"));
    assert!(out.contains("    functions: &[\n        (0u32, fa_0),\n    ],\n"));
    assert!(out.contains("fn fa_0(f: &FunctionData, args: CallArgs, env: &mut Env)"));
    assert!(!out.contains("fn call_value"));
}

#[test]
fn a_recursive_closure_rebuilds_itself_instead_of_capturing_its_cell() {
    let out = gen("such outer:\n    such rec much n:\n        return rec(n)\n    wow\n    return rec\nwow\nwow\n");
    assert!(
        out.contains("fn cb_1(mut v_n: Value, env: &mut Env)"),
        "{out}"
    );
    assert!(
        out.contains("let v_rec = Value::function(1u32, \"rec\", Vec::new());"),
        "{out}"
    );
    assert!(
        out.contains("cell_set(&v_rec, Value::function(1u32, \"rec\", Vec::new()));"),
        "{out}"
    );
}

#[test]
fn a_loop_renews_the_cells_its_body_declares_and_binds_its_variable_afresh() {
    let out = gen("such f:\n    such fs = []\n    for k in [1]:\n        such j = k\n        such h:\n            return [k, j]\n        wow\n        fs.append(h)\n    return fs\nwow\nwow\n");
    assert!(out.contains("v_j = new_cell(Value::None);\n"), "{out}");
    assert!(out.contains("v_h = new_cell(Value::None);\n"), "{out}");
    assert!(out.contains("v_k = new_cell(item);"), "{out}");
}

#[test]
fn a_function_in_a_top_level_loop_captures_its_pass_s_global_cells() {
    let out = gen("such fs = []\nfor k in [1]:\n    such h:\n        return k\n    wow\n    fs.append(h)\nwow\n");
    assert!(out.contains("    v_k: Option<Cell>,\n"), "{out}");
    assert!(out.contains("env.v_k = Some(new_cell(item));"), "{out}");
    assert!(
        out.contains("Vec::from([global_cell(&env.v_k, \"k\")?])"),
        "{out}"
    );
}

#[test]
fn keyword_arguments_through_a_value_travel_by_name() {
    let out = gen("such xs = [2, 1]\nxs.sort(reverse = true)\nwow\n");
    assert!(
        out.contains("CallArgs::keyed(Vec::new(), Vec::from([(\"reverse\", Value::Bool(true))]))")
    );
    let out = gen("such f = much a, b = 1: a + b\nbark f(1, b = 2)\nwow\n");
    assert!(out.contains(
        "CallArgs::keyed(Vec::from([Value::int(1i64)]), Vec::from([(\"b\", Value::int(2i64))]))"
    ));
}
