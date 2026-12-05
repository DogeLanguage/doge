use super::check_src;

fn err(source: &str) -> crate::diagnostics::Diagnostic {
    check_src(source).expect_err("the program should fail the checker")
}

#[test]
fn builtin_arity_error_is_precise() {
    let diag = err("bark len(1, 2, 3)\nwow\n");
    assert_eq!(diag.headline(), "very args. much wrong.");
    assert_eq!(diag.message, "len takes 1 argument, got 3");
    assert_eq!(diag.hint.as_deref(), Some("len(thing)"));

    let range = err("bark range(1, 2, 3, 4)\nwow\n");
    assert_eq!(range.message, "range takes 1 to 3 arguments, got 4");
}

#[test]
fn function_arity_error_is_precise() {
    let diag = err("such add2 much a, b:\n    return a + b\nwow\nbark add2(1)\nwow\n");
    assert_eq!(diag.headline(), "very args. much wrong.");
    assert_eq!(diag.message, "add2 takes 2 arguments, got 1");
    assert_eq!(diag.hint.as_deref(), Some("add2(a, b)"));
}

#[test]
fn arity_wording_reads_or_for_one_optional_and_to_for_a_range() {
    let one =
        err("such greet much name, mood = \"happy\":\n    return name\nwow\nbark greet()\nwow\n");
    assert_eq!(one.message, "greet takes 1 or 2 arguments, got 0");
    let range = err("such f much a, b = 1, c = 2:\n    return a\nwow\nbark f(1, 2, 3, 4)\nwow\n");
    assert_eq!(range.message, "f takes 1 to 3 arguments, got 4");
}

#[test]
fn variadic_arity_error_says_at_least() {
    let diag = err("such party much host, many rest:\n    return host\nwow\nparty()\nwow\n");
    assert_eq!(diag.message, "party takes at least 1 argument, got 0");
}

#[test]
fn a_keyword_filled_call_counts_every_argument() {
    let diag = err("such f much a, b:\n    return a\nwow\nf(b = 1)\nwow\n");
    assert_eq!(diag.message, "f takes 2 arguments, got 1");
}

#[test]
fn unknown_keyword_argument_is_an_error() {
    let diag = err("such greet much name:\n    return name\nwow\ngreet(mood = 1)\nwow\n");
    assert_eq!(diag.headline(), "very keyword. much unknown.");
    assert_eq!(diag.message, "greet has no parameter mood");
}

#[test]
fn keyword_arguments_on_a_method_bind_when_it_runs() {
    let src = "many Shibe:\n    such speak much mood:\n        return mood\n    wow\nwow\nsuch k = Shibe()\nk.speak(mood = 1)\nwow\n";
    assert!(check_src(src).is_ok());
    assert!(check_src("such xs = [1]\nxs.sort(reverse = true)\nwow\n").is_ok());
    let diag = err("such xs = [1]\nxs.sort(reverse = missing)\nwow\n");
    assert_eq!(diag.headline(), "very unknown. much name.");
}

#[test]
fn direct_nested_call_keeps_compile_time_arity() {
    let diag = err(
        "such outer:\n    such add2 much a, b:\n        return a + b\n    wow\n    return add2(1)\nwow\nwow\n",
    );
    assert_eq!(diag.headline(), "very args. much wrong.");
    assert_eq!(diag.message, "add2 takes 2 arguments, got 1");
}

#[test]
fn a_nested_function_binds_its_keywords_at_compile_time() {
    let direct = "such outer:\n    such a much x:\n        return x\n    wow\n    return a(y = 1)\nwow\nwow\n";
    let diag = err(direct);
    assert_eq!(diag.headline(), "very keyword. much unknown.");
    assert_eq!(diag.message, "a has no parameter y");
    let sibling = "such outer:\n    such a much x:\n        return x\n    wow\n    such b:\n        return a(y = 1)\n    wow\n    return b()\nwow\nwow\n";
    assert!(check_src(sibling).is_ok());
}

#[test]
fn a_spread_call_checks_the_keywords_it_can() {
    let header = "such f much a, b = 1:\n    return a\nwow\nsuch xs = [1]\n";
    assert!(check_src(&format!("{header}f(many xs, b = 2)\nwow\n")).is_ok());
    let diag = err(&format!("{header}f(many xs, c = 2)\nwow\n"));
    assert_eq!(diag.message, "f has no parameter c");
    let diag = err(&format!("{header}f(1, many xs, a = 2)\nwow\n"));
    assert_eq!(diag.message, "f got parameter a twice");
    let diag = err("such xs = [1]\nbark sorted(many xs, items = 1)\nwow\n");
    assert_eq!(
        diag.message,
        "sorted takes items by position, not by keyword"
    );
}

#[test]
fn a_stdlib_function_takes_its_optional_parameter_by_name() {
    assert!(check_src("so nerd\nbark nerd.round(1.25, digits = 1)\nwow\n").is_ok());
    let diag = err("so nerd\nbark nerd.round(x = 1.25)\nwow\n");
    assert_eq!(diag.headline(), "very keyword. much unknown.");
    assert_eq!(
        diag.message,
        "nerd.round takes x by position, not by keyword"
    );
    let diag = err("so nerd\nbark nerd.round(1.25, places = 1)\nwow\n");
    assert_eq!(diag.message, "nerd.round has no parameter places");
    assert_eq!(
        diag.hint.as_deref(),
        Some("nerd.round(x) or nerd.round(x, digits)")
    );
}

#[test]
fn a_local_shadows_a_top_level_function() {
    let src =
        "such f much a:\n    return a\nwow\nsuch g much f:\n    return f(1, 2, 3)\nwow\nwow\n";
    assert!(check_src(src).is_ok());
}

#[test]
fn constructor_arity_is_checked_against_init() {
    let diag = err("many Shibe:\n    such init much name, age:\n        self.name = name\n    wow\nwow\nsuch k = Shibe(\"x\")\nwow\n");
    assert_eq!(diag.headline(), "very args. much wrong.");
    assert_eq!(diag.message, "Shibe takes 2 arguments, got 1");
    assert_eq!(diag.hint.as_deref(), Some("Shibe(name, age)"));

    let no_init =
        err("many Thing:\n    such go:\n        bark 1\n    wow\nwow\nsuch t = Thing(1)\nwow\n");
    assert_eq!(no_init.message, "Thing takes 0 arguments, got 1");
    assert_eq!(no_init.hint.as_deref(), Some("Thing()"));

    let inherited = err("many A:\n    such init much name:\n        self.name = name\n    wow\nwow\nmany B much A:\n    such greet:\n        return self.name\n    wow\nwow\nsuch b = B()\nwow\n");
    assert_eq!(inherited.message, "B takes 1 argument, got 0");
}

#[test]
fn super_call_arity_is_checked_against_the_parent_method() {
    let diag = err("many A:\n    such go much n:\n        return n\n    wow\nwow\nmany B much A:\n    such go:\n        return super.go()\n    wow\nwow\nwow\n");
    assert_eq!(diag.message, "A.go takes 1 argument, got 0");
    assert_eq!(diag.hint.as_deref(), Some("A.go(n)"));
}

#[test]
fn reassigning_a_function_object_or_module_is_an_error() {
    let nested = err(
        "such outer:\n    such inner:\n        bark 1\n    wow\n    very inner = 5\nwow\nwow\n",
    );
    assert_eq!(nested.headline(), "very function. much fixed.");
    let top = err("such greet:\n    bark 1\nwow\nvery greet = 5\nwow\n");
    assert_eq!(top.headline(), "very function. much fixed.");
    let class =
        err("many Shibe:\n    such go:\n        bark 1\n    wow\nwow\nvery Shibe = 5\nwow\n");
    assert_eq!(class.headline(), "very object. much fixed.");
    let module = err("so nerd\nnerd = 5\nwow\n");
    assert_eq!(module.headline(), "very module. much fixed.");
    let member = err("so nerd\nnerd.x = 5\nwow\n");
    assert_eq!(member.headline(), "very module. much fixed.");
    assert_eq!(member.message, "cannot assign into a module");
}

#[test]
fn module_member_diagnostics() {
    let unknown = err("so nerd\nbark nerd.bogus(1)\nwow\n");
    assert_eq!(unknown.headline(), "very module. much unknown.");
    assert_eq!(unknown.message, "nerd has no member bogus");

    let arity = err("so nerd\nbark nerd.sqrt(1, 2)\nwow\n");
    assert_eq!(arity.headline(), "very args. much wrong.");
    assert_eq!(arity.message, "nerd.sqrt takes 1 argument, got 2");
    assert_eq!(arity.hint.as_deref(), Some("nerd.sqrt(x)"));

    let constant = err("so nerd\nbark nerd.pi(1)\nwow\n");
    assert_eq!(constant.headline(), "very module. much confuse.");
    assert_eq!(constant.message, "nerd.pi is a constant, not a function");

    let value = err("so nerd\nbark nerd\nwow\n");
    assert_eq!(value.message, "nerd is a module, not a value");

    let called = err("so nerd\nbark nerd(1)\nwow\n");
    assert_eq!(called.message, "nerd is a module, not a function");
}

#[test]
fn a_local_shadows_a_module() {
    assert!(check_src("so nerd\nsuch f much nerd:\n    return nerd(1)\nwow\nwow\n").is_ok());
}

#[test]
fn definitions_below_the_top_level_are_errors() {
    let import = err("such f:\n    so nerd\nwow\nwow\n");
    assert_eq!(import.headline(), "very nested. much import.");
    let object = err("such f:\n    many Inner:\n        such g:\n            bark 1\n        wow\n    wow\nwow\nwow\n");
    assert_eq!(object.headline(), "very nested. much object.");
}

#[test]
fn a_misspelt_keyword_argument_suggests_the_parameter() {
    let source =
        "such greet much name, mood = 1:\n    return name\nwow\nbark greet(\"a\", mod = 2)\nwow\n";
    let err = check_src(source).unwrap_err();
    assert_eq!(
        err.hint.as_deref(),
        Some("did you mean mood? greet(name, mood = …)")
    );
}

/// The rewrite the one deprecation warning in `body` (after `so strings`)
/// offers, applied to the source, or its hint when it offers no edit.
fn deprecation_fix(body: &str) -> String {
    let source = format!("so strings\n{body}\nwow\n");
    let script = crate::parser::parse("test.doge", &source).expect("parse should succeed");
    let diags = crate::check::check("test.doge", &source, &script).into_vec();
    let found: Vec<_> = diags
        .iter()
        .filter(|d| d.code == crate::diagnostics::codes::DEPRECATED_MEMBER)
        .collect();
    assert_eq!(found.len(), 1, "{diags:?}");
    let Some(fix) = &found[0].suggestion else {
        return found[0].hint.clone().unwrap_or_default();
    };
    let mut fixed = source.clone();
    fixed.replace_range(
        fix.span.start as usize..fix.span.end as usize,
        &fix.replacement,
    );
    fixed
        .strip_prefix("so strings\n")
        .and_then(|rest| rest.strip_suffix("\nwow\n"))
        .unwrap_or_default()
        .to_string()
}

#[test]
fn a_deprecated_member_rewrites_to_a_method_on_its_first_argument() {
    assert_eq!(
        deprecation_fix("bark strings.beeg(name)"),
        "bark name.upper()"
    );
    assert_eq!(
        deprecation_fix("bark strings.smoll(a + \"!\")"),
        "bark (a + \"!\").lower()"
    );
    assert_eq!(deprecation_fix("bark strings.trim(-1)"), "bark (-1).trim()");
    assert_eq!(
        deprecation_fix("bark strings.join(xs[1:], \", \")"),
        "bark xs[1:].join(\", \")"
    );
    assert_eq!(
        deprecation_fix("bark \"{strings.beeg(\"x\")}\""),
        "bark \"{\"x\".upper()}\""
    );
}

#[test]
fn a_deprecated_contains_becomes_in_bracketed_where_precedence_needs_it() {
    assert_eq!(
        deprecation_fix("bark strings.contains(s, x)"),
        "bark x in s"
    );
    assert_eq!(
        deprecation_fix("if strings.contains(s, a or b):\n    bark 1"),
        "if (a or b) in s:\n    bark 1"
    );
    assert_eq!(
        deprecation_fix("such ok = not strings.contains(s, \"x\") and y"),
        "such ok = not \"x\" in s and y"
    );
    assert_eq!(
        deprecation_fix("bark strings.contains(s, x) == false"),
        "bark (x in s) == false"
    );
    assert_eq!(
        deprecation_fix("bark f(strings.contains(s, x), 2)"),
        "bark f(x in s, 2)"
    );
    assert_eq!(
        deprecation_fix("bark 1 + strings.contains(s, x)"),
        "bark 1 + (x in s)"
    );
    assert_eq!(
        deprecation_fix("bark x in strings.contains(s, x)"),
        "bark x in (x in s)"
    );
}

#[test]
fn a_deprecated_index_only_hints_because_absent_is_none_not_minus_one() {
    let hint = deprecation_fix("bark strings.index(s, \"x\")");
    assert_eq!(
        hint,
        "write s.index_of(\"x\"), but index_of gives none, not -1, when the text is absent"
    );
}

#[test]
fn a_call_spread_over_lines_still_gets_its_rewrite() {
    assert_eq!(
        deprecation_fix("bark strings.join(\n    xs,\n    \"-\")"),
        "bark xs.join(\"-\")"
    );
}

#[test]
fn a_local_named_like_the_module_is_not_deprecated() {
    let source = "so strings\nsuch f much strings:\n    return strings.beeg(1)\nwow\nbark f(1)\nbark strings.trim(\" \")\nwow\n";
    let script = crate::parser::parse("test.doge", source).expect("parse should succeed");
    let found: Vec<_> = crate::check::check("test.doge", source, &script)
        .into_vec()
        .into_iter()
        .filter(|d| d.code == crate::diagnostics::codes::DEPRECATED_MEMBER)
        .map(|d| d.span.line)
        .collect();
    assert_eq!(found, [6]);
}
