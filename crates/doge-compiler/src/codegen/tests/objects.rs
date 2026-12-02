use super::gen;

#[test]
fn method_read_as_a_value_binds_and_emits_the_gate() {
    // `such f = a.speak` reads a method as a value: `attr_get_or_bind` binds it,
    // and `class_has_method` is the object-receiver gate, listing every method.
    let out = gen(
        "many Shibe:\n    such speak:\n        return 1\n    wow\nwow\nsuch a = Shibe()\nsuch f = a.speak\nwow\n",
    )
    .unwrap();
    assert!(out.contains("attr_get_or_bind(&env.v_a.clone(), \"speak\", &class_has_method)"));
    assert!(out.contains("fn class_has_method(class_id: u32, name: &str) -> bool"));
    assert!(out.contains("(0u32, \"speak\")"));
}

#[test]
fn calling_a_bound_method_routes_through_call_method() {
    // Reading then calling a method value forces the method dispatcher to exist
    // even though no method is called directly by name.
    let out = gen(
        "many Shibe:\n    such speak:\n        return 1\n    wow\nwow\nsuch a = Shibe()\nsuch f = a.speak\nf()\nwow\n",
    )
    .unwrap();
    assert!(out.contains("if let Value::BoundMethod(m) = &callee"));
    assert!(out.contains("call_method(m.receiver.clone(), &m.method, args, env)"));
    assert!(out.contains("fn call_method(recv: Value"));
}

#[test]
fn attr_get_and_set_emission() {
    // A field read as a value binds a method when there is no field, so it emits
    // `attr_get_or_bind`; a field write is still a plain `attr_set`.
    let out = gen("such x = 1\nx.name = 2\nbark x.name\nwow\n").unwrap();
    assert!(out.contains("attr_set(&env.v_x.clone(), \"name\", Value::int(2i64))?;"));
    assert!(out.contains("attr_get_or_bind(&env.v_x.clone(), \"name\", &class_has_method)?"));
}

#[test]
fn attr_in_try_breaks_to_label() {
    let out = gen("such x = 1\npls\n    bark x.name\noh no err!\n    bark err\nwow\n").unwrap();
    assert!(out.contains(
        "match attr_get_or_bind(&env.v_x.clone(), \"name\", &class_has_method) { Ok(v) => v, Err(e) => break 'p0 Err(e) }"
    ));
}

#[test]
fn method_call_is_dynamic() {
    let out =
        gen("many S:\n    such go:\n        bark 1\n    wow\nwow\nsuch a = S()\na.go()\nwow\n")
            .unwrap();
    assert!(out.contains("call_method(env.v_a.clone(), \"go\", vec![], &mut *env)?"));
    assert!(out.contains("object_class_id(&recv)?"));
    assert!(out.contains(
        "if !matches!(recv, Value::Object(_)) { return builtin_method(&recv, name, args, &mut |f, a| call_value(f, a, &mut *env)); }"
    ));
    assert!(out.contains("fn call_value(callee: Value"));
}

#[test]
fn self_resolves_to_param() {
    let out = gen("many Shibe:\n    such speak:\n        bark self\n    wow\nwow\nsuch k = Shibe()\nk.speak()\nwow\n").unwrap();
    assert!(out.contains("fn mb_0_speak(mut v_self: Value, env: &mut Env)"));
    assert!(out.contains("bark(&v_self.clone())"));
}

#[test]
fn constructor_arity_error_is_precise() {
    let err = gen("many Shibe:\n    such init much name, age:\n        self.name = name\n    wow\nwow\nsuch k = Shibe(\"x\")\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very args. much wrong.");
    assert_eq!(err.message, "Shibe takes 2 arguments, got 1");
    assert_eq!(err.hint.as_deref(), Some("Shibe(name, age)"));
}

#[test]
fn no_init_class_takes_no_args() {
    let out =
        gen("many Thing:\n    such go:\n        bark 1\n    wow\nwow\nsuch t = Thing()\nwow\n")
            .unwrap();
    assert!(out.contains("fn n_0(env: &mut Env) -> DogeResult<Value> {"));
    assert!(out.contains("let obj = Value::object(0u32, \"Thing\");"));
    assert!(!out.contains("mf_0_init"));
    let err =
        gen("many Thing:\n    such go:\n        bark 1\n    wow\nwow\nsuch t = Thing(1)\nwow\n")
            .unwrap_err();
    assert_eq!(err.message, "Thing takes 0 arguments, got 1");
    assert_eq!(err.hint.as_deref(), Some("Thing()"));
}

#[test]
fn class_as_value_constructs_a_class_value() {
    // A bare class name used as a value builds a `Value::class` over its
    // constructor arm — its id follows the builtins (there are eight).
    let out = gen("many Shibe:\n    such go:\n        bark 1\n    wow\nwow\nsuch g = Shibe\nwow\n")
        .unwrap();
    assert!(out.contains("env.v_g = Value::class(8u32, \"Shibe\");"));
}

#[test]
fn calling_a_class_value_dispatches_to_the_constructor() {
    // Calling the stored class value routes through `call_function`, whose ctor
    // arm checks arity against `init` and calls the class's `n_<id>` constructor.
    let out =
        gen("many Shibe:\n    such init much n:\n        self.n = n\n    wow\nwow\nsuch g = Shibe\nsuch s = g(1)\nwow\n")
            .unwrap();
    assert!(out.contains("Value::class(8u32, \"Shibe\")"));
    assert!(out.contains("8u32 => {"));
    assert!(out.contains("function_arity_error(\"Shibe\", 1usize, Some(1usize), args.len())"));
    assert!(out.contains("n_0(args.remove(0), &mut *env)"));
}

#[test]
fn assign_to_class_name_is_an_error() {
    let err = gen("many Shibe:\n    such go:\n        bark 1\n    wow\nwow\nvery Shibe = 5\nwow\n")
        .unwrap_err();
    assert_eq!(err.headline, "very object. much fixed.");
}

#[test]
fn nested_objdef_is_an_error() {
    let err = gen("such f:\n    many Inner:\n        such g:\n            bark 1\n        wow\n    wow\nwow\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very nested. much object.");
}

/// A child dispatches its inherited methods to the ancestor that defines them,
/// while its own methods override. `B much A` inherits `foo` (defined by class 0)
/// and overrides `bar`.
#[test]
fn inherited_methods_dispatch_to_the_defining_class() {
    let src = "many A:\n    such foo:\n        return 1\n    wow\n    such bar:\n        return 2\n    wow\nwow\nmany B much A:\n    such bar:\n        return 3\n    wow\nwow\nsuch b = B()\nbark b.foo()\nbark b.bar()\nwow\n";
    let out = gen(src).unwrap();
    // B (class 1) inherits foo from A (class 0), overrides bar with its own mf_1_bar.
    assert!(
        out.contains("(1u32, \"foo\") => {"),
        "B dispatches foo:\n{out}"
    );
    assert!(
        out.contains("mf_0_foo(recv"),
        "B's foo calls A's wrapper mf_0_foo:\n{out}"
    );
    assert!(
        out.contains("(1u32, \"bar\") => {"),
        "B dispatches bar:\n{out}"
    );
    assert!(
        out.contains("mf_1_bar(recv"),
        "B's bar overrides with mf_1_bar:\n{out}"
    );
}

/// A child with no `init` of its own constructs through its parent's `init`.
#[test]
fn child_inherits_the_parent_init() {
    let src = "many A:\n    such init much name:\n        self.name = name\n    wow\nwow\nmany B much A:\n    such greet:\n        return self.name\n    wow\nwow\nsuch b = B(\"kabosu\")\nwow\n";
    let out = gen(src).unwrap();
    // n_1 (B's constructor) runs A's init wrapper, mf_0_init, on the new object.
    assert!(
        out.contains("fn n_1(v_name: Value, env: &mut Env)"),
        "B's constructor takes A's init parameters:\n{out}"
    );
    assert!(
        out.contains("mf_0_init(obj.clone()"),
        "B's constructor runs the inherited init:\n{out}"
    );
    // A wrong argument count is checked against the inherited init.
    let err = gen("many A:\n    such init much name:\n        self.name = name\n    wow\nwow\nmany B much A:\n    such greet:\n        return self.name\n    wow\nwow\nsuch b = B()\nwow\n").unwrap_err();
    assert_eq!(err.message, "B takes 1 argument, got 0");
}

/// `super.method(args)` resolves statically to the nearest ancestor that defines
/// the method, called with the current `self` as the receiver.
#[test]
fn super_call_targets_the_parent_wrapper() {
    let src = "many A:\n    such speak:\n        return 1\n    wow\nwow\nmany B much A:\n    such speak:\n        return super.speak()\n    wow\nwow\nsuch b = B()\nbark b.speak()\nwow\n";
    let out = gen(src).unwrap();
    assert!(
        out.contains("mf_0_speak(v_self.clone(), &mut *env)"),
        "super.speak() in B calls A's wrapper with self:\n{out}"
    );
}

/// `super` outside a method (or in a class without a parent) is caught by the
/// checker; codegen never reaches it in a checked program. Reaching codegen
/// directly still errors rather than panicking.
#[test]
fn super_without_a_parent_class_is_a_codegen_error() {
    let err =
        gen("many A:\n    such go:\n        return super.foo()\n    wow\nwow\nsuch a = A()\nwow\n")
            .unwrap_err();
    assert_eq!(err.headline, "very super. much orphan.");
}
