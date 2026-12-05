use super::*;
use crate::parser::parse;

mod calls;
mod flow;
mod session;

/// The first error a check finds, if any (warnings are not errors).
pub(super) fn first_error(diags: Diagnostics) -> Result<(), Diagnostic> {
    match diags
        .into_vec()
        .into_iter()
        .find(|d| d.severity() == crate::Severity::Error)
    {
        Some(diag) => Err(diag),
        None => Ok(()),
    }
}

pub(super) fn check_src(source: &str) -> Result<(), Diagnostic> {
    let script = parse("test.doge", source).expect("parse should succeed");
    first_error(check("test.doge", source, &script))
}

/// Every diagnostic, errors and warnings, rendered.
pub(super) fn all(source: &str) -> Vec<(&'static str, String)> {
    let script = parse("test.doge", source).expect("parse should succeed");
    check("test.doge", source, &script)
        .into_vec()
        .into_iter()
        .map(|d| (d.code.id, d.message.clone()))
        .collect()
}

#[test]
fn clean_program_passes() {
    assert!(check_src("such x = 1\nbark x\nwow\n").is_ok());
}

#[test]
fn a_default_and_variadic_header_checks_cleanly() {
    assert!(
        check_src("such f much a, b = 2, many rest:\n    return a\nwow\nbark f(1)\nwow\n").is_ok()
    );
}

#[test]
fn duplicate_parameter_names_are_rejected() {
    let err = check_src("such f much a, a:\n    return a\nwow\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very twice. much name.");
    let variadic = check_src("such f much a, many a:\n    return a\nwow\nwow\n").unwrap_err();
    assert_eq!(variadic.headline(), "very twice. much name.");
}

#[test]
fn assign_to_undeclared_is_an_error() {
    let err = check_src("x = 1\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very undeclared. much assign.");
}

#[test]
fn assigning_a_builtin_name_needs_a_declaration_first() {
    let err = check_src("len = 5\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very undeclared. much assign.");
    let err = check_src("such f:\n    str += \"x\"\nwow\nwow\n").unwrap_err();
    assert_eq!(err.message, "cannot assign to str before it is declared");
    assert!(check_src("such len = 5\nlen = 6\nwow\n").is_ok());
}

#[test]
fn very_assign_to_undeclared_is_an_error() {
    let err = check_src("very x = 1\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very undeclared. much assign.");
}

#[test]
fn reassigning_a_const_is_an_error() {
    let err = check_src("so PI = 3\nPI = 4\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very const. much fixed.");
}

#[test]
fn reading_an_undeclared_name_is_an_error() {
    let err = check_src("bark nope\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very unknown. much name.");
}

#[test]
fn augmented_assign_to_undeclared_is_an_error() {
    let err = check_src("count += 1\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very undeclared. much assign.");
}

#[test]
fn augmented_assign_to_a_const_is_an_error() {
    let err = check_src("so N = 3\nN += 1\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very const. much fixed.");
}

#[test]
fn augmented_assign_to_a_declared_name_passes() {
    assert!(check_src("such n = 1\nn += 2\nbark n\nwow\n").is_ok());
}

#[test]
fn destructuring_declaration_binds_every_name() {
    assert!(check_src(
        "such xs = [1, 2, 3]\nsuch a, b, many rest = xs\nbark a\nbark b\nbark rest\nwow\n"
    )
    .is_ok());
}

#[test]
fn destructuring_reassignment_needs_declared_targets() {
    let err = check_src("such a = 1\nsuch xs = [1, 2]\na, b = xs\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very undeclared. much assign.");
}

#[test]
fn repeated_destructuring_name_is_an_error() {
    let err = check_src("such xs = [1, 2]\nsuch a, a = xs\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very twice. much name.");
}

#[test]
fn for_loop_destructuring_binds_its_variables() {
    assert!(
        check_src("such d = {\"a\": 1}\nfor k, v in d:\n    bark k\n    bark v\nwow\n").is_ok()
    );
}

#[test]
fn slice_and_ternary_resolve_their_names() {
    assert!(check_src("such xs = [1, 2, 3]\nbark xs[0:2]\nwow\n").is_ok());
    // A name used only inside a slice bound must still be declared.
    let err = check_src("such xs = [1]\nbark xs[lo:hi]\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very unknown. much name.");
    // Both ternary branches are checked.
    let err = check_src("bark 1 if true else missing\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very unknown. much name.");
}

#[test]
fn bork_outside_loop_is_an_error() {
    let err = check_src("bork\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very bork. much nowhere.");
}

#[test]
fn continue_outside_loop_is_an_error() {
    let err = check_src("continue\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very continue. much nowhere.");
}

#[test]
fn return_outside_function_is_an_error() {
    let err = check_src("return 1\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very return. much lost.");
}

#[test]
fn bork_inside_loop_is_fine() {
    assert!(check_src("such xs = [1]\nfor x in xs:\n    bork\nwow\n").is_ok());
}

#[test]
fn return_inside_function_is_fine() {
    assert!(check_src("such f:\n    return 1\nwow\nwow\n").is_ok());
}

#[test]
fn mutual_recursion_is_allowed() {
    // `a` calls `b`, defined later; both are top-level names via the pre-pass.
    let src = "such a:\n    b()\nwow\nsuch b:\n    a()\nwow\nwow\n";
    assert!(check_src(src).is_ok());
}

#[test]
fn params_and_self_are_in_scope() {
    let func = "such greet much name:\n    bark name\nwow\nwow\n";
    assert!(check_src(func).is_ok());
    let method = "many Shibe:\n    such speak:\n        bark self\n    wow\nwow\nwow\n";
    assert!(check_src(method).is_ok());
}

#[test]
fn builtin_names_are_known() {
    assert!(check_src("such xs = [1]\nbark len(xs)\nwow\n").is_ok());
}

#[test]
fn duplicate_function_names_are_an_error() {
    let err = check_src("such f:\n    bark 1\nwow\nsuch f:\n    bark 2\nwow\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very twice. much name.");
}

#[test]
fn function_clashing_with_a_variable_is_an_error() {
    let err = check_src("such x = 1\nsuch x:\n    bark 1\nwow\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very twice. much name.");
}

#[test]
fn function_named_like_a_builtin_shadows_it_with_a_warning() {
    let found = all("such len:\n    bark 1\nwow\nlen()\nwow\n");
    assert_eq!(
        found,
        [("W0303", "len shadows the builtin len in this file".into())]
    );
}

#[test]
fn loop_variable_and_error_name_shadow_a_builtin_only_in_their_block() {
    let found = all(
        "such n = len([1])\nfor len in [1]:\n    bark len\nfor len in [2]:\n    bark len\npls\n    bonk \"a\"\noh no type!\n    bark type\nbark len([n]) + type(1)\nwow\n",
    );
    assert_eq!(
        found,
        [
            ("W0303", "len shadows the builtin len in this loop".into()),
            ("W0303", "len shadows the builtin len in this loop".into()),
            (
                "W0303",
                "type shadows the builtin type in this handler".into()
            ),
        ]
    );
}
#[test]
fn duplicate_class_names_are_an_error() {
    let err =
            check_src("many Shibe:\n    such a:\n        bark 1\n    wow\nwow\nmany Shibe:\n    such b:\n        bark 2\n    wow\nwow\nwow\n")
                .unwrap_err();
    assert_eq!(err.headline(), "very twice. much name.");
}

#[test]
fn class_and_parameter_named_like_a_builtin_shadow_it_with_a_warning() {
    let found =
        all("many len:\n    such a much str:\n        return str\n    wow\nwow\nbark len\nwow\n");
    assert_eq!(
        found,
        [
            ("W0303", "len shadows the builtin len in this file".into()),
            (
                "W0303",
                "str shadows the builtin str in this function".into()
            )
        ]
    );
}

#[test]
fn import_clashing_with_a_variable_is_an_error() {
    let err = check_src("such nerd = 1\nso nerd\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very twice. much name.");
}

#[test]
fn importing_the_same_module_twice_is_an_error() {
    let err = check_src("so nerd\nso nerd\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very twice. much name.");
}

#[test]
fn duplicate_method_in_one_class_is_an_error() {
    let err = check_src(
            "many Shibe:\n    such speak:\n        bark 1\n    wow\n    such speak:\n        bark 2\n    wow\nwow\nwow\n",
        )
        .unwrap_err();
    assert_eq!(err.headline(), "very twice. much name.");
    assert!(err.message.contains("method"));
}

#[test]
fn top_level_use_before_declaration_is_an_error() {
    // `y` is a top-level name, but used before its declaration line.
    let err = check_src("bark y\nsuch y = 1\nwow\n").unwrap_err();
    assert_eq!(err.headline(), "very unknown. much name.");
}

#[test]
fn nested_function_sees_enclosing_locals() {
    // `inner` reads and writes `count`, a local of `outer`.
    let src = "such outer:\n    such count = 0\n    such inner:\n        very count = count + 1\n    wow\n    inner()\nwow\nwow\n";
    assert!(check_src(src).is_ok());
}

#[test]
fn nested_sibling_functions_can_call_each_other() {
    // `a` calls `b`, defined later in the same body.
    let src = "such outer:\n    such a:\n        b()\n    wow\n    such b:\n        bark 1\n    wow\n    a()\nwow\nwow\n";
    assert!(check_src(src).is_ok());
}

#[test]
fn unknown_name_in_a_nested_function_is_still_an_error() {
    let src = "such outer:\n    such inner:\n        bark nope\n    wow\nwow\nwow\n";
    let err = check_src(src).unwrap_err();
    assert_eq!(err.headline(), "very unknown. much name.");
}

#[test]
fn nested_function_clashing_with_a_local_is_an_error() {
    let src = "such outer:\n    such x = 1\n    such x:\n        bark 1\n    wow\nwow\nwow\n";
    let err = check_src(src).unwrap_err();
    assert_eq!(err.headline(), "very twice. much name.");
}

#[test]
fn bork_inside_a_nested_function_cannot_cross_the_outer_loop() {
    // The loop is in `outer`; `inner`'s body is a fresh function scope, so
    // `bork` has no loop to break.
    let src = "such outer:\n    such xs = [1]\n    for x in xs:\n        such inner:\n            bork\n        wow\n    bark 1\nwow\nwow\n";
    let err = check_src(src).unwrap_err();
    assert_eq!(err.headline(), "very bork. much nowhere.");
}

#[test]
fn inheritance_from_an_unknown_class_is_an_error() {
    let src = "many Corgi much Nope:\n    such go:\n        return 1\n    wow\nwow\nwow\n";
    let err = check_src(src).unwrap_err();
    assert_eq!(err.headline(), "very parent. much unknown.");
}

#[test]
fn an_inheritance_cycle_is_an_error() {
    let src = "many A much B:\n    such g:\n        return 1\n    wow\nwow\nmany B much A:\n    such h:\n        return 2\n    wow\nwow\nwow\n";
    let err = check_src(src).unwrap_err();
    assert_eq!(err.headline(), "very loop. much family.");
}

#[test]
fn clean_inheritance_with_super_passes() {
    let src = "many A:\n    such init much n:\n        self.n = n\n    wow\n    such go:\n        return self.n\n    wow\nwow\nmany B much A:\n    such go:\n        return super.go()\n    wow\nwow\nsuch b = B(1)\nbark b.go()\nwow\n";
    assert!(check_src(src).is_ok());
}

#[test]
fn super_outside_a_method_is_an_error() {
    let src = "such f:\n    return super.foo()\nwow\nwow\n";
    let err = check_src(src).unwrap_err();
    assert_eq!(err.headline(), "very super. much lost.");
}

#[test]
fn super_in_a_class_without_a_parent_is_an_error() {
    let src = "many A:\n    such go:\n        return super.foo()\n    wow\nwow\nwow\n";
    let err = check_src(src).unwrap_err();
    assert_eq!(err.headline(), "very super. much orphan.");
}

#[test]
fn super_to_an_unknown_method_is_an_error() {
    let src = "many A:\n    such go:\n        return 1\n    wow\nwow\nmany B much A:\n    such go2:\n        return super.nope()\n    wow\nwow\nwow\n";
    let err = check_src(src).unwrap_err();
    assert_eq!(err.headline(), "very super. much unknown.");
}

pub(super) fn snippet(source: &str, session: &SessionScope) -> Result<(), Diagnostic> {
    let script = match crate::parser::parse_repl("repl.doge", source) {
        crate::parser::ReplParse::Complete(script) => script,
        _ => panic!("snippet did not parse: {source:?}"),
    };
    first_error(check_snippet("repl.doge", source, &script, session))
}

fn session_with_globals(names: &[&str]) -> SessionScope {
    SessionScope {
        globals: names.iter().map(|n| n.to_string()).collect(),
        ..SessionScope::default()
    }
}

#[test]
fn a_prior_session_name_is_in_scope() {
    let session = session_with_globals(&["x"]);
    assert!(snippet("bark x\n", &session).is_ok());
    assert!(snippet("bark x + 1\n", &session).is_ok());
}

#[test]
fn an_unknown_name_is_still_an_error() {
    assert!(snippet("bark nope\n", &SessionScope::empty()).is_err());
}

#[test]
fn a_snippet_may_redefine_an_earlier_name() {
    let session = session_with_globals(&["greet"]);
    assert!(snippet("such greet:\n    return 2\nwow\n", &session).is_ok());
    assert!(snippet("such x = 1\n", &session_with_globals(&["x"])).is_ok());
}

#[test]
fn reassigning_a_session_constant_stays_an_error() {
    let session = SessionScope {
        globals: vec!["PI".to_string()],
        consts: vec!["PI".to_string()],
        ..SessionScope::default()
    };
    let err = snippet("PI = 4\n", &session).unwrap_err();
    assert_eq!(err.headline(), "very const. much fixed.");
}

#[test]
fn every_statement_with_an_error_is_reported_once() {
    let found = all("bark a + b\nbark c\nsuch f much x, x:\n    return y\nwow\nbork\nwow\n");
    let codes: Vec<&str> = found.iter().map(|(code, _)| *code).collect();
    assert_eq!(codes, ["E0301", "E0301", "E0302", "E0301", "E0309"]);
    assert_eq!(found[0].1, "doge does not know the name a");
}

#[test]
fn a_name_bound_by_a_failing_statement_is_still_bound() {
    let found = all("such x = nope\nbark x\nfor i in nada:\n    bark i\nwow\n");
    let codes: Vec<&str> = found.iter().map(|(code, _)| *code).collect();
    assert_eq!(codes, ["E0301", "E0301"]);
}

#[test]
fn every_duplicate_and_parent_problem_is_reported() {
    let found = all(
        "such f:\n    return 1\nwow\nsuch f:\n    return 2\nwow\nsuch f:\n    return 3\nwow\n\
         many A much Nope:\n    such go:\n        return 1\n    wow\nwow\n\
         many B much Missing:\n    such go:\n        return 1\n    wow\nwow\nwow\n",
    );
    let codes: Vec<&str> = found.iter().map(|(code, _)| *code).collect();
    assert_eq!(codes, ["E0302", "E0302", "E0501", "E0501"]);
}

#[test]
fn an_unknown_name_says_why() {
    let hint = |source: &str| {
        check_src(source)
            .unwrap_err()
            .hint
            .clone()
            .unwrap_or_default()
    };
    assert_eq!(
        hint("such count = 1\nbark coutn\nwow\n"),
        "did you mean count?"
    );
    assert_eq!(hint("bark True\nwow\n"), "did you mean true?");
    assert_eq!(
        hint("bark nil\nwow\n"),
        "doge writes nothing as none: write none"
    );
    assert_eq!(
        hint("bark g\nsuch g = 5\nwow\n"),
        "move this use below line 2"
    );
    assert_eq!(hint("bark zzz\nwow\n"), "declare it first: such zzz = …");
    let this = "many P:\n    such go:\n        return this\n    wow\nwow\nwow\n";
    assert_eq!(
        hint(this),
        "a method reaches its object through self: write self"
    );
    let elsewhere = check_src(
        "such f:\n    such inner = 1\n    return inner\nwow\nsuch g:\n    return inner\nwow\nwow\n",
    )
    .unwrap_err();
    assert_eq!(elsewhere.labels[0].span.line, 2);
    assert_eq!(
        elsewhere.labels[0].message,
        "inner belongs to another function here"
    );
}

#[test]
fn member_and_super_typos_suggest_the_close_name() {
    let hint = |source: &str| {
        check_src(source)
            .unwrap_err()
            .hint
            .clone()
            .unwrap_or_default()
    };
    assert_eq!(
        hint("so nerd\nbark nerd.sqr(4)\nwow\n"),
        "did you mean nerd.sqrt?"
    );
    let sup = "many A:\n    such greet:\n        return 1\n    wow\nwow\nmany B much A:\n    such go:\n        return super.gret()\n    wow\nwow\nwow\n";
    assert_eq!(hint(sup), "did you mean super.greet(…)?");
}

#[test]
fn a_users_own_print_or_break_is_a_plain_name() {
    let source = "such print much x:\n    return x\nwow\nprint(1)\nwow\n";
    assert!(all(source).is_empty());
    let foreign = all("print(1)\nwow\n");
    assert_eq!(foreign[0].0, "E0213");
}

/// The warnings a source raises, as `(code, line of the message)` pairs.
fn warnings(source: &str) -> Vec<(&'static str, String)> {
    all(source)
        .into_iter()
        .filter(|(code, _)| code.starts_with('W'))
        .collect()
}

#[test]
fn code_after_a_block_exit_is_unreachable() {
    let source = "such f much n:\n    if n:\n        return 1\n    elif n == 2:\n        bonk \"x\"\n    else:\n        return 3\n    bark n\nwow\n\
                  for i in range(2):\n    pls\n        bork\n    oh no e!\n        continue\n    bark i\nwhile true:\n    bork\n    such later:\n        return 1\n    wow\nbark f(1)\nwow\n";
    let found = warnings(source);
    assert_eq!(
        found,
        [
            ("W0301", "this code never runs".into()),
            ("W0301", "this code never runs".into())
        ]
    );
    // An if without an else, and a pls whose handler falls through, can still go on.
    let open = "such f much n:\n    if n:\n        return 1\n    pls\n        return 2\n    oh no e!\n        bark e\n    return 3\nwow\nbark f(1)\nwow\n";
    assert!(warnings(open).is_empty());
}

#[test]
fn unused_locals_are_reported_but_not_params_error_names_or_underscores() {
    let source = "such f much a, b = 1:\n    such x = 1\n    such _y = 2\n    such z = 3\n    z = 4\n    such used = 5\n    such closure:\n        return used\n    wow\n    for i in range(2):\n        pls\n            bark closure()\n        oh no e!\n            bark 0\n    return a\nwow\nsuch top = 1\nbark f(1)\nwow\n";
    let found = warnings(source);
    assert_eq!(
        found,
        [
            ("W0302", "x is never used".into()),
            ("W0302", "z is assigned but never read".into()),
            ("W0302", "i is never used".into()),
        ]
    );
    assert!(
        warnings("such f:\n    such n = 0\n    n += 1\n    return 1\nwow\nbark f()\nwow\n")
            .is_empty()
    );
}

#[test]
fn an_unused_import_suggests_deleting_its_whole_line() {
    for source in [
        "so hunt\nso nerd  # maths\nbark hunt.test(\"x\", \"x\")\nwow\n",
        "so hunt\r\nso nerd  # maths\r\nbark hunt.test(\"x\", \"x\")\r\nwow\r\n",
    ] {
        let script = parse("test.doge", source).expect("parse should succeed");
        let diags = check("test.doge", source, &script).into_vec();
        let fix = diags[0].suggestion.as_ref().expect("a fix");
        let mut fixed = source.to_string();
        fixed.replace_range(
            fix.span.start as usize..fix.span.end as usize,
            &fix.replacement,
        );
        assert_eq!(
            fixed,
            source
                .replace("so nerd  # maths\r\n", "")
                .replace("so nerd  # maths\n", "")
        );
        assert_eq!(
            (
                fix.span.line,
                fix.span.col,
                fix.span.end_line,
                fix.span.end_col
            ),
            (2, 1, 3, 1)
        );
        assert_eq!(fix.message, "remove the line so nerd");
    }
}

#[test]
fn an_import_is_used_by_any_mention_even_in_a_method() {
    assert_eq!(
        warnings("so nerd\nwow\n"),
        [("W0601", "nerd is imported but never used".into())]
    );
    let method = "so nerd\nmany P:\n    such go:\n        return nerd.pi\n    wow\nwow\nwow\n";
    assert!(warnings(method).is_empty());
    let session = SessionScope::empty();
    let script = match crate::parser::parse_repl("repl.doge", "so nerd\n") {
        crate::parser::ReplParse::Complete(script) => script,
        _ => panic!("parses"),
    };
    assert!(check_snippet("repl.doge", "so nerd\n", &script, &session).is_empty());
}
