use super::gen;

#[test]
fn decl_inside_if_is_hoisted() {
    let out = gen("such c = 1\nif c:\n    such y = 2\nbark y\nwow\n").unwrap();
    assert!(out.contains("    v_y: Value,\n"));
    assert!(out.contains("env.v_y = Value::int(2i64);"));
    assert!(out.contains("let _ = bark(&env.v_y.clone());"));
}

#[test]
fn for_variable_is_hoisted() {
    let out = gen("such xs = [1, 2]\nfor x in xs:\n    bark x\nwow\n").unwrap();
    assert!(out.contains("    v_x: Value,\n"));
    assert!(out.contains("'l0: for item in iter_value(&env.v_xs.clone())? {"));
    assert!(out.contains("env.v_x = item;"));
}

#[test]
fn destructuring_declaration_unpacks_into_each_binding() {
    let out = gen("such a, b = [1, 2]\nbark a\nwow\n").unwrap();
    assert!(out.contains("let vals0 = unpack_value(&src0, 2, false)?;"));
    assert!(out.contains("env.v_a = vals0[0].clone();"));
    assert!(out.contains("env.v_b = vals0[1].clone();"));
}

#[test]
fn destructuring_with_a_collector_passes_the_rest_flag() {
    let out = gen("such first, many rest = [1, 2, 3]\nbark first\nwow\n").unwrap();
    assert!(out.contains("let vals0 = unpack_value(&src0, 1, true)?;"));
    assert!(out.contains("env.v_first = vals0[0].clone();"));
    assert!(out.contains("env.v_rest = vals0[1].clone();"));
}

#[test]
fn for_loop_destructuring_unpacks_each_item() {
    let out = gen("such d = {\"a\": 1}\nfor k, v in d:\n    bark k\nwow\n").unwrap();
    assert!(out.contains("'l0: for item in iter_value(&env.v_d.clone())? {"));
    assert!(out.contains("let vals1 = unpack_value(&src1, 2, false)?;"));
}

#[test]
fn const_compiles_like_decl() {
    let out = gen("so PI = 3\nbark PI\nwow\n").unwrap();
    assert!(out.contains("    v_PI: Value,\n"));
    assert!(out.contains("env.v_PI = Value::int(3i64);"));
    assert!(out.contains("let _ = bark(&env.v_PI.clone());"));
}

#[test]
fn try_block_shape() {
    let out = gen("such x = 0\npls\n    very x = 1 // 0\noh no err!\n    bark err\nwow\n").unwrap();
    assert!(out.contains("let attempt0: DogeResult<()> = 'p0: {"));
    assert!(out.contains("Err(e) => break 'p0 Err(e)"));
    assert!(out.contains("if let Err(e) = attempt0 {"));
    assert!(out.contains("env.v_err = error_value(&e, \"examples/hello.doge\", env.cur_line);"));
}

#[test]
fn bonk_returns_err() {
    let out = gen("bonk \"nope\"\nwow\n").unwrap();
    assert!(out.contains("return Err(bonk_error(&Value::str(\"nope\")));"));
}

#[test]
fn bonk_in_try_breaks_to_label() {
    let out = gen("pls\n    bonk \"nope\"\noh no err!\n    bark err\nwow\n").unwrap();
    assert!(out.contains("break 'p0 Err(bonk_error(&Value::str(\"nope\")));"));
}

#[test]
fn loops_are_labeled_and_bork_uses_labels() {
    // A bork inside a pls inside a for must break the labeled loop, crossing
    // the labeled try block.
    let out =
            gen("such xs = [1]\nfor x in xs:\n    pls\n        bork\n    oh no err!\n        bark err\nwow\n")
                .unwrap();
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
        )
        .unwrap();
    assert!(out.contains("let mut v_step: Value = Value::None;"));
    assert!(out.contains("env.v_total = add(env.v_total.clone(), v_step.clone())?;"));
}

#[test]
fn bare_return_and_missing_return_yield_none() {
    let out = gen("such f:\n    return\nwow\nf()\nwow\n").unwrap();
    assert!(out.contains("return Ok(Value::None);"));
    assert!(out.contains("    Ok(Value::None)\n}\n"));
}
