use super::gen;

#[test]
fn method_read_as_a_value_binds_and_emits_the_gate() {
    // `such f = a.speak` reads a method as a value: `attr_get_or_bind` binds it,
    // and `class_has_method` gates object receivers on the dispatch table.
    let out = gen(
        "many Shibe:\n    such speak:\n        return 1\n    wow\nwow\nsuch a = Shibe()\nsuch f = a.speak\nwow\n",
    );
    assert!(out
        .contains("attr_get_or_bind(global_ref(&env.v_a, \"a\")?, \"speak\", &class_has_method)"));
    assert!(out.contains("fn class_has_method(class_id: u32, name: &str) -> bool"));
    assert!(out.contains("    DISPATCH.has_method(class_id, name)\n"));
    assert!(out.contains("        &[Method::new(\"speak\", ma_13_speak)],\n"));
}

#[test]
fn calling_a_bound_method_routes_through_call_method() {
    // The runtime routes a called method value to the class's method arm, so
    // the arm exists even though no method is called directly by name.
    let out = gen(
        "many Shibe:\n    such speak:\n        return 1\n    wow\nwow\nsuch a = Shibe()\nsuch f = a.speak\nf()\nwow\n",
    );
    assert!(out.contains("fn call_value(callee: Value"));
    assert!(out.contains("fn ma_13_speak(recv: Value, args: CallArgs, env: &mut Env)"));
    assert!(!out.contains("fn call_method"));
}

#[test]
fn attr_get_and_set_emission() {
    // A field read as a value binds a method when there is no field, so it emits
    // `attr_get_or_bind`; a field write is still a plain `attr_set`.
    let out = gen("such x = 1\nx.name = 2\nbark x.name\nwow\n");
    assert!(out.contains("attr_set(&global_get(&env.v_x, \"x\")?, \"name\", Value::int(2i64))?;"));
    assert!(out
        .contains("attr_get_or_bind(global_ref(&env.v_x, \"x\")?, \"name\", &class_has_method)?"));
}

#[test]
fn attr_in_try_breaks_to_label() {
    let out = gen("such x = 1\npls\n    bark x.name\noh no err!\n    bark err\nwow\n");
    assert!(out.contains(
        "match attr_get_or_bind((match global_ref(&env.v_x, \"x\") { Ok(v) => v, Err(e) => break 'p0 Err(e) }), \"name\", &class_has_method) { Ok(v) => v, Err(e) => break 'p0 Err(e) }"
    ));
}

#[test]
fn method_call_is_dynamic() {
    let out =
        gen("many S:\n    such go:\n        bark 1\n    wow\nwow\nsuch a = S()\na.go()\nwow\n");
    assert!(
        out.contains("call_method(global_get(&env.v_a, \"a\")?, \"go\", Vec::new(), &mut *env)?")
    );
    assert!(out.contains("    DISPATCH.call_member((recv, name), member, args.into(), env)\n"));
}

#[test]
fn self_resolves_to_param() {
    let out = gen("many Shibe:\n    such speak:\n        bark self\n    wow\nwow\nsuch k = Shibe()\nk.speak()\nwow\n");
    assert!(out.contains("fn mb_13_speak(mut v_self: Value, env: &mut Env)"));
    assert!(out.contains("bark(&v_self, &mut NoHooks)?"));
}

#[test]
fn no_init_class_takes_no_args() {
    let out =
        gen("many Thing:\n    such go:\n        bark 1\n    wow\nwow\nsuch t = Thing()\nwow\n");
    assert!(out.contains("fn n_13(env: &mut Env) -> DogeResult<Value> {"));
    assert!(out.contains("let obj = Value::object(13u32, \"Thing\");"));
    assert!(!out.contains("mf_13_init"));
}

#[test]
fn class_as_value_constructs_a_class_value() {
    // A bare class name used as a value builds a `Value::class` over its
    // constructor arm; its id follows the builtins.
    let out = gen("many Shibe:\n    such go:\n        bark 1\n    wow\nwow\nsuch g = Shibe\nwow\n");
    let id = crate::builtins::BUILTINS.len();
    assert!(out.contains(&format!(
        "env.v_g = Some(Value::class({id}u32, \"Shibe\"));"
    )));
}

#[test]
fn calling_a_class_value_dispatches_to_the_constructor() {
    // Calling the stored class value runs its function arm, which binds against
    // `init` and calls the class's `n_<id>` constructor.
    let out =
        gen("many Shibe:\n    such init much n:\n        self.n = n\n    wow\nwow\nsuch g = Shibe\nsuch s = g(1)\nwow\n");
    let id = crate::builtins::BUILTINS.len();
    assert!(out.contains(&format!("Value::class({id}u32, \"Shibe\")")));
    assert!(out.contains(&format!("        ({id}u32, fa_{id}),\n")));
    assert!(out.contains("let [b0] = bind_args(\"Shibe\", args, &[\"n\"], &[], None)?;"));
    assert!(out.contains("    n_13(b0, env)\n"));
}

/// A child dispatches its inherited methods to the ancestor that defines them,
/// while its own methods override. `B much A` inherits `foo` (defined by class 0)
/// and overrides `bar`.
#[test]
fn inherited_methods_dispatch_to_the_defining_class() {
    let src = "many A:\n    such foo:\n        return 1\n    wow\n    such bar:\n        return 2\n    wow\nwow\nmany B much A:\n    such bar:\n        return 3\n    wow\nwow\nsuch b = B()\nbark b.foo()\nbark b.bar()\nwow\n";
    let out = gen(src);
    // B (class 1) shares A's (class 0) arm for foo and has its own for bar, its
    // table sorted by name.
    assert!(
        out.contains(
            "        &[Method::new(\"bar\", ma_13_bar), Method::new(\"foo\", ma_13_foo)],\n        &[Method::new(\"bar\", ma_14_bar), Method::new(\"foo\", ma_13_foo)],\n"
        ),
        "B inherits foo and overrides bar:\n{out}"
    );
    assert!(out.contains("    mf_13_foo(recv, env)\n"), "{out}");
    assert!(out.contains("    mf_14_bar(recv, env)\n"), "{out}");
    // An arity error names the class whose header the call binds to, as the
    // interpreter and the checker's `super` call do.
    assert!(
        !out.contains("bind_args(\"B.foo\"") && out.contains("bind_args(\"A.foo\""),
        "B's inherited foo binds as A.foo:\n{out}"
    );
}

/// A child with no `init` of its own constructs through its parent's `init`.
#[test]
fn child_inherits_the_parent_init() {
    let src = "many A:\n    such init much name:\n        self.name = name\n    wow\nwow\nmany B much A:\n    such greet:\n        return self.name\n    wow\nwow\nsuch b = B(\"kabosu\")\nwow\n";
    let out = gen(src);
    // n_14 (B's constructor) runs A's init wrapper, mf_13_init, on the new object.
    assert!(
        out.contains("fn n_14(v_name: Value, env: &mut Env)"),
        "B's constructor takes A's init parameters:\n{out}"
    );
    assert!(
        out.contains("mf_13_init(obj.clone()"),
        "B's constructor runs the inherited init:\n{out}"
    );
}

/// `super.method(args)` resolves statically to the nearest ancestor that defines
/// the method, called with the current `self` as the receiver.
#[test]
fn super_call_targets_the_parent_wrapper() {
    let src = "many A:\n    such speak:\n        return 1\n    wow\nwow\nmany B much A:\n    such speak:\n        return super.speak()\n    wow\nwow\nsuch b = B()\nbark b.speak()\nwow\n";
    let out = gen(src);
    assert!(
        out.contains("mf_13_speak(v_self.clone(), &mut *env)"),
        "super.speak() in B calls A's wrapper with self:\n{out}"
    );
}
