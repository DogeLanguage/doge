//! Lambdas, comprehensions, and call-site spreads.

use super::*;

/// The dump of the first statement's tree.
fn tree(source: &str) -> String {
    dump(&parse_ok(source))
}

#[test]
fn a_lambda_takes_a_header_and_one_greedy_expression() {
    let got = tree("such f = much x, n = 1, many rest: x * n\nwow\n");
    assert!(got.contains("Lambda much x, n = …, many rest\n"), "{got}");
    assert!(got.contains("body\n        Binary *"), "{got}");
    assert!(tree("such f = much: 42\nwow\n").contains("Lambda\n"));
}

#[test]
fn a_lambda_body_runs_to_the_end_of_its_expression() {
    let got = tree("such f = much x: x if x else 0\nwow\n");
    assert!(got.contains("body\n        Ternary"), "{got}");
    let called = tree("bark (much x: x * 2)(3)\nwow\n");
    assert!(called.contains("callee\n        Lambda much x"), "{called}");
}

#[test]
fn a_lambda_body_is_never_a_statement() {
    for source in [
        "such f = much x: bark x\nwow\n",
        "such f = much: return 1\nwow\n",
    ] {
        assert_eq!(parse_err(source).headline(), "very inline. much statement.");
    }
    let err = parse_err("such f = much x: y = x\nwow\n");
    assert_eq!(err.headline(), "very inline. much statement.");
    let hint = |source: &str| parse_err(source).hint.clone();
    assert_eq!(
        hint("such f = much: total = 1\nwow\n").as_deref(),
        Some("give it a name and a body: such f: … wow")
    );
    assert_eq!(
        hint("such f = much a, b = 1, many rest: bark a\nwow\n").as_deref(),
        Some("give it a name and a body: such f much a, b = …, many rest: … wow")
    );
    assert_eq!(
        hint("bark [much x: bark x]\nwow\n").as_deref(),
        Some("give it a name and a body: such action much x: … wow")
    );
    let fix = parse_err("such f = much x: return x\nwow\n")
        .suggestion
        .clone();
    let fix = fix.expect("return before an expression has a fix");
    assert_eq!(
        (fix.span.col, fix.span.end_col, fix.replacement.as_str()),
        (18, 25, "")
    );
    assert!(parse_err("such f = much: return\nwow\n")
        .suggestion
        .is_none());
    assert_eq!(
        parse_err("such f = much x x\nwow\n").headline(),
        "very much. much colon."
    );
}

#[test]
fn a_bracket_with_a_for_after_its_first_item_is_a_comprehension() {
    let list = tree("bark [x * 2 for x in xs if x > 0]\nwow\n");
    assert!(list.contains("Comprehension List\n"), "{list}");
    assert!(list.contains("for x\n"), "{list}");
    assert!(list.contains("if\n"), "{list}");
    let dict = tree("bark {k: v for k, v in pairs}\nwow\n");
    assert!(
        dict.contains("Comprehension Dict\n") && dict.contains("for k, v\n"),
        "{dict}"
    );
    let set = tree("bark {len(w) for w in words}\nwow\n");
    assert!(set.contains("Comprehension Set\n"), "{set}");
}

#[test]
fn a_comprehension_takes_several_for_clauses_and_filters_in_order() {
    let got =
        tree("bark [x for row in grid if row for x in row if x for first, many rest in x]\nwow\n");
    let clauses: Vec<&str> = got
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("for ") || *line == "if")
        .collect();
    assert_eq!(
        clauses,
        ["for row", "if", "for x", "if", "for first, many rest"]
    );
}

#[test]
fn an_iterable_and_a_filter_stop_before_if() {
    let got = tree("bark [a if a else b for a in xs if a]\nwow\n");
    assert!(got.contains("item\n        Ternary"), "{got}");
    let err = parse_err("bark [x if x > 0 for x in xs]\nwow\n");
    assert_eq!(err.headline(), "very filter. much misplaced.");
}

#[test]
fn a_spread_is_a_call_argument_before_any_keyword() {
    let got = tree("f(1, many xs, many [2])\nwow\n");
    assert_eq!(got.matches("Spread\n").count(), 2, "{got}");
    assert!(tree("super.init(many args)\nwow\n").contains("Spread"));
    let err = parse_err("f(a = 1, many xs)\nwow\n");
    assert_eq!(err.headline(), "very order. much muddle.");
    for source in [
        "bark [0, many xs]\nwow\n",
        "bark many xs\nwow\n",
        "bark {many xs}\nwow\n",
    ] {
        assert_eq!(parse_err(source).headline(), "very spread. much lost.");
    }
}

#[test]
fn a_for_in_parentheses_asks_for_brackets() {
    for source in [
        "bark sum(x for x in xs)\nwow\n",
        "bark (x for x in xs)\nwow\n",
    ] {
        let err = parse_err(source);
        assert_eq!(err.headline(), "very error. much confuse.");
        assert_eq!(
            err.hint.as_deref(),
            Some("a comprehension needs brackets: [x for x in xs]")
        );
    }
}
