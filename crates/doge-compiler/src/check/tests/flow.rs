//! Definite assignment, redeclaration, constants, and loop-scoped names.

use super::all;

fn codes(source: &str) -> Vec<&'static str> {
    all(source).into_iter().map(|(code, _)| code).collect()
}

#[test]
fn a_name_set_on_only_some_paths_is_not_set_after_them() {
    let found = all("such f much c:\n    if c:\n        such v = 1\n    return v\nwow\nwow\n");
    assert_eq!(found, [("E0311", "v might not be set here".into())]);
    assert_eq!(codes("if false:\n    such w = 1\nbark w\nwow\n"), ["E0311"]);
    assert_eq!(
        codes("for i in [1]:\n    such last = i\nbark last\nwow\n"),
        ["E0311"]
    );
}

#[test]
fn every_path_that_sets_a_name_makes_it_set() {
    assert!(codes("such f much c:\n    if c:\n        such x = 1\n    else:\n        such x = 2\n    return x\nwow\nwow\n").is_empty());
    assert!(codes("if true:\n    such inner = 2\nbark inner\nwow\n").is_empty());
    assert!(codes(
        "such f much c:\n    if c:\n        return 0\n    such y = 1\n    return y\nwow\nwow\n"
    )
    .is_empty());
    assert!(codes("while true:\n    such got = 1\n    bork\nbark got\nwow\n").is_empty());
    assert!(codes("pls\n    such a = 1\noh no e!\n    such a = 2\nbark a\nwow\n").is_empty());
    assert!(codes("such n = none\nfor i in [1]:\n    n = i\nbark n\nwow\n").is_empty());
}

#[test]
fn a_nested_function_is_used_only_where_what_it_captures_is_set() {
    let src = "such f much c:\n    if c:\n        such label = 1\n    such show:\n        return label\n    wow\n    return show()\nwow\nwow\n";
    let found = all(src);
    assert_eq!(
        found,
        [(
            "E0311",
            "show uses label, which might not be set here".into()
        )]
    );
    let mutual = "such f:\n    such even much n:\n        return n == 0 or odd(n - 1)\n    wow\n    such odd much n:\n        return n != 0 and even(n - 1)\n    wow\n    return even(4)\nwow\nwow\n";
    assert!(codes(mutual).is_empty());
    assert_eq!(
        codes("such f:\n    bark g()\n    such g:\n        return 1\n    wow\nwow\nwow\n"),
        ["E0311"]
    );
}

#[test]
fn a_function_in_a_top_level_loop_needs_that_pass_s_names_set() {
    let src = "for k in [1]:\n    if k > 0:\n        such j = k\n    such h:\n        return j\n    wow\n    h()\nwow\n";
    assert_eq!(codes(src), ["E0311"]);
    let later =
        "for k in [1]:\n    such h:\n        return j\n    wow\n    such j = k\n    h()\nwow\n";
    assert_eq!(codes(later), ["E0301"]);
    assert!(codes("for k in [1]:\n    such j = k\n    such h:\n        return [k, j]\n    wow\n    h()\nwow\n").is_empty());
}

#[test]
fn a_second_such_of_a_name_is_an_error() {
    let found = all("such x = 1\nsuch x = 5\nbark x\nwow\n");
    assert_eq!(found, [("E0302", "x is already declared".into())]);
    assert_eq!(
        codes("such f much y:\n    such y = 3\n    return y\nwow\nwow\n"),
        ["E0302"]
    );
    assert!(codes("for i in [1, 2]:\n    such twice = i\n    bark twice\nwow\n").is_empty());
}

#[test]
fn a_constant_is_bound_once_and_a_function_may_reuse_its_name() {
    assert_eq!(codes("so K = 1\nso K = 2\nbark K\nwow\n"), ["E0304"]);
    assert_eq!(codes("so K = 1\nsuch K = 2\nbark K\nwow\n"), ["E0304"]);
    assert_eq!(codes("such J = 1\nso J = 2\nbark J\nwow\n"), ["E0302"]);
    assert_eq!(
        codes("so K = 1\nfor K in [1]:\n    bark K\nwow\n"),
        ["E0304"]
    );
    assert_eq!(
        codes("so K = 1\npls\n    bonk \"x\"\noh no K!\n    bark K\nwow\n"),
        ["E0304"]
    );
    assert_eq!(
        codes("so K = 1\nsuch a, K = [1, 2]\nbark a\nwow\n"),
        ["E0304"]
    );
    assert_eq!(codes("so K = 1\nsuch f:\n    K = 2\nwow\nwow\n"), ["E0304"]);
    assert!(codes("so K = 1\nsuch f much K:\n    return K\nwow\nsuch g:\n    such K = 2\n    K = 3\n    return K\nwow\nbark [f(1), g(), K]\nwow\n").is_empty());
}

#[test]
fn a_loop_variable_lives_in_its_loop_and_needs_a_name_of_its_own() {
    let found = all("for i in [1]:\n    bark i\nbark i\nwow\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "E0301");
    assert!(codes("for i in [1]:\n    bark i\nfor i in [2]:\n    bark i\nwow\n").is_empty());
    assert_eq!(
        codes("such i = 0\nfor i in [1]:\n    bark i\nwow\n"),
        ["E0302"]
    );
    assert_eq!(
        codes("for i in [1]:\n    for i in [2]:\n        bark i\nwow\n"),
        ["E0302"]
    );
    assert_eq!(
        codes("such f:\n    pls\n        bonk \"x\"\n    oh no err!\n        bark err\n    return err\nwow\nwow\n"),
        ["E0301"]
    );
}

#[test]
fn a_function_sees_every_top_level_name() {
    assert!(
        codes("if true:\n    such inner = 2\nsuch f:\n    return inner\nwow\nbark f()\nwow\n")
            .is_empty()
    );
    assert!(
        codes("for k in [1]:\n    such seen = k\nsuch f:\n    return seen\nwow\nwow\n").is_empty()
    );
}
