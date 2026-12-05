use super::{gen, gen_with_sites};

#[test]
fn decl_inside_if_is_hoisted() {
    let out = gen("such c = 1\nif c:\n    such y = 2\nelse:\n    such y = 3\nbark y\nwow\n");
    assert!(out.contains("    v_y: Option<Value>,\n"));
    assert!(out.contains("env.v_y = Some(Value::int(2i64));"));
    assert!(out.contains("let _ = bark(global_ref(&env.v_y, \"y\")?, &mut NoHooks)?;"));
}

#[test]
fn for_variable_is_hoisted() {
    let out = gen("such xs = [1, 2]\nfor x in xs:\n    bark x\nwow\n");
    assert!(out.contains("    v_x: Option<Value>,\n"));
    assert!(out.contains("'l0: for item in iter_value(global_get(&env.v_xs, \"xs\")?)? {"));
    assert!(out.contains("env.v_x = Some(item);"));
}

#[test]
fn destructuring_declaration_unpacks_into_each_binding() {
    let out = gen("such a, b = [1, 2]\nbark a\nwow\n");
    assert!(out.contains("let vals0 = unpack_value(src0, 2, false)?;"));
    assert!(out.contains("env.v_a = Some(vals0[0].clone());"));
    assert!(out.contains("env.v_b = Some(vals0[1].clone());"));
}

#[test]
fn destructuring_with_a_collector_passes_the_rest_flag() {
    let out = gen("such first, many rest = [1, 2, 3]\nbark first\nwow\n");
    assert!(out.contains("let vals0 = unpack_value(src0, 1, true)?;"));
    assert!(out.contains("env.v_first = Some(vals0[0].clone());"));
    assert!(out.contains("env.v_rest = Some(vals0[1].clone());"));
}

#[test]
fn for_loop_destructuring_unpacks_each_item() {
    let out = gen("such d = {\"a\": 1}\nfor k, v in d:\n    bark k\nwow\n");
    assert!(out.contains("'l0: for item in iter_value(global_get(&env.v_d, \"d\")?)? {"));
    assert!(out.contains("let vals1 = unpack_value(src1, 2, false)?;"));
}

#[test]
fn const_compiles_like_decl() {
    let out = gen("so PI = 3\nbark PI\nwow\n");
    assert!(out.contains("    v_PI: Option<Value>,\n"));
    assert!(out.contains("env.v_PI = Some(Value::int(3i64));"));
    assert!(out.contains("let _ = bark(global_ref(&env.v_PI, \"PI\")?, &mut NoHooks)?;"));
}

#[test]
fn try_block_shape() {
    let out = gen("such x = 0\npls\n    very x = 1 // 0\noh no err!\n    bark err\nwow\n");
    assert!(out.contains("let attempt0: DogeResult<()> = 'p0: {"));
    assert!(out.contains("Err(e) => break 'p0 Err(e)"));
    assert!(out.contains("if let Err(e) = attempt0 {"));
    assert!(out.contains("env.v_err = Some(error_value(&e, FILES));"));
}

#[test]
fn bonk_returns_err() {
    let out = gen("bonk \"nope\"\nwow\n");
    assert!(out.contains("return Err(bonk_error(&str_const(0), &mut NoHooks));"));
}

#[test]
fn bonk_in_try_breaks_to_label() {
    let out = gen("pls\n    bonk \"nope\"\noh no err!\n    bark err\nwow\n");
    assert!(out.contains("break 'p0 Err(bonk_error(&str_const(0), &mut NoHooks));"));
}

#[test]
fn loops_are_labeled_and_bork_uses_labels() {
    // A bork inside a pls inside a for must break the labeled loop, crossing
    // the labeled try block.
    let out =
            gen("such xs = [1]\nfor x in xs:\n    pls\n        bork\n    oh no err!\n        bark err\nwow\n");
    assert!(out.contains("'l0: for item in"));
    assert!(out.contains("'p1: {"));
    assert!(out.contains("break 'l0;"));
}

#[test]
fn fn_local_vs_global_resolution() {
    // The function reassigns a top-level name (env field) and declares its
    // own local (a plain `v_`).
    let out = gen(
            "such total = 0\nsuch tally much n:\n    such step = n\n    very total = total + step\n    return total\nwow\nbark tally(2)\nwow\n",
        );
    assert!(out.contains("let mut v_step: Value = Value::None;"));
    assert!(out.contains(
        "{ let old0 = global_get(&env.v_total, \"total\")?; let tail0 = v_step.clone(); add_assign(env.v_total.get_or_insert(Value::None), old0, &tail0)?; }"
    ));
}

#[test]
fn bare_return_and_missing_return_yield_none() {
    let out = gen("such f:\n    return\nwow\nf()\nwow\n");
    assert!(out.contains("return Ok(Value::None);"));
    assert!(out.contains("        Ok(Value::None)\n    }\n"));
}

/// Every failure is located at a static site: the failing expression or
/// statement, in the function it is in. A parameter default fails at the call
/// that needed it, and each site is emitted once.
#[test]
fn failures_are_located_at_static_sites() {
    let out = gen_with_sites(
        "many Pup:\n    such go much n:\n        bonk n\n    wow\nwow\nsuch f much a, b = {}:\n    return a // 2\nwow\nbark f(1) + f(1)\nwow\n",
    );
    assert!(out.contains("static SITES: [Frame; 6] = ["), "{out}");
    for site in [
        "site(0, 9, 6, 9, 10, \"\")",
        "site(0, 9, 1, 9, 17, \"\")",
        "site(0, 7, 12, 7, 18, \"f\")",
        "site(0, 3, 9, 3, 15, \"Pup.go\")",
    ] {
        assert_eq!(out.matches(site).count(), 1, "{site} once:\n{out}");
    }
    assert!(
        out.contains("f_f(Value::int(1i64), Value::dict_from_pairs(Vec::new()).at(&SITES[0])?, &mut *env).at(&SITES[0])?"),
        "{out}"
    );
    assert!(
        out.contains("return Err(bonk_error(&v_n.clone(), &mut NoHooks).at(SITES[5].clone()));"),
        "{out}"
    );
}
