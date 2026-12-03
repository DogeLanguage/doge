//! Error recovery, other languages' syntax, and the REPL's incomplete input.

use super::*;

/// Every syntax error's line and code, in order.
fn error_lines(source: &str) -> Vec<(u32, &'static str)> {
    parse_errs(source)
        .iter()
        .map(|d| (d.span.line, d.code.id))
        .collect()
}

#[test]
fn every_failed_statement_is_reported_once_and_parsing_goes_on() {
    let source = "bark )\nbark 1\nsuch = 2\nbark (1 + )\nwow\n";
    assert_eq!(
        error_lines(source),
        [(1, "E0201"), (3, "E0201"), (4, "E0201")]
    );
}

#[test]
fn a_block_whose_header_fails_is_skipped_whole() {
    let source =
        "if x y:\n    bark )\n    bark (\nelif z:\n    bark ]\nelse:\n    bark ]\nbark 1 2\nwow\n";
    assert_eq!(error_lines(source), [(1, "E0201"), (8, "E0201")]);
}

#[test]
fn a_failed_definition_header_takes_its_wow_with_it() {
    let source = "such f much a b:\n    bark a\nwow\nmany P much:\n    such go:\n        bark 1\n    wow\nwow\nbark 2\nwow\n";
    assert_eq!(error_lines(source), [(1, "E0201"), (4, "E0201")]);
    // The script's own wow is never taken, so a missing one is still reported once.
    assert_eq!(error_lines("def f():\n    bark 1\nwow\n"), [(1, "E0204")]);
}

#[test]
fn an_error_inside_a_block_keeps_the_rest_of_the_block() {
    let source = "such f:\n    bark )\n    bark 1 2\n    bark ]\nwow\nbark f()\nwow\n";
    assert_eq!(
        error_lines(source),
        [(2, "E0201"), (3, "E0201"), (4, "E0201")]
    );
}

#[test]
fn a_lexical_error_silences_the_parse_errors_it_causes() {
    assert_eq!(
        error_lines("bark 1 @ 2\nbark ]\nwow\n"),
        [(1, "E0101"), (2, "E0201")]
    );
    assert_eq!(error_lines("bark \"open\nbark 1\nwow\n"), [(1, "E0105")]);
    assert_eq!(error_lines("such 9lives = 1\nwow\n"), [(1, "E0112")]);
    assert_eq!(error_lines("bark [1,\n"), [(1, "E0104")]);
}

#[test]
fn a_stray_indent_or_clause_is_named_for_what_it_is() {
    let indent = parse_err("bark 1\n    bark 2\nwow\n");
    assert_eq!(
        indent.message,
        "this line is indented, but no block starts here"
    );
    let stray = parse_err("while x:\n    bark 1\nelse:\n    bark 2\nwow\n");
    assert_eq!(
        stray.hint.as_deref(),
        Some("elif and else only continue an if block, and doge loops have no else")
    );
}

#[test]
fn slips_doge_can_read_past_are_reported_without_losing_the_statement() {
    let found = parse_errs("if x = 1:\n    bark 1\nelse if !x:\n    bark 2\nwow\n");
    let fixes: Vec<&str> = found
        .iter()
        .map(|d| d.suggestion.as_ref().map_or("", |s| s.replacement.as_str()))
        .collect();
    assert_eq!(fixes, ["==", "elif", "not "]);
}

#[test]
fn foreign_statements_name_the_doge_spelling() {
    let fix = |source: &str| {
        let diag = parse_err(source);
        assert_eq!(diag.code, codes::FOREIGN_SYNTAX, "{source}");
        diag.suggestion.clone().map(|s| s.replacement)
    };
    assert_eq!(fix("print \"hi\"\nwow\n").as_deref(), Some("bark"));
    assert_eq!(
        fix("fn add(a, b):\n    return a\nwow\n").as_deref(),
        Some("such add much a, b:")
    );
    assert_eq!(fix("const K = 1\nwow\n").as_deref(), Some("so"));
    assert_eq!(fix("throw \"x\"\nwow\n").as_deref(), Some("bonk"));
    assert_eq!(fix("elsif x:\n    bark 1\nwow\n").as_deref(), Some("elif"));
    assert_eq!(fix("n--\nwow\n").as_deref(), Some("n -= 1"));
    assert_eq!(fix("from x import y\nwow\n"), None);
    let class = parse_err("class Pup(Dog):\n    bark 1\nwow\n");
    assert_eq!(
        class.suggestion.clone().map(|s| s.replacement).as_deref(),
        Some("many Pup much Dog:")
    );
    // A user's own `print` is a plain call, and a name next to a value is a typo.
    assert!(parse("t.doge", "print(1)\nwow\n").is_ok());
    let typo = parse_err("brak 1\nwow\n");
    assert_eq!(
        typo.suggestion.clone().map(|s| s.replacement).as_deref(),
        Some("bark")
    );
}

#[test]
fn a_header_missing_its_colon_gets_one_inserted() {
    let diag = parse_err("if x\n    bark 1\nwow\n");
    let fix = diag.suggestion.clone().expect("a fix");
    assert_eq!(
        (fix.span.col, fix.span.end_col, fix.replacement.as_str()),
        (5, 5, ":")
    );
}

#[test]
fn repl_input_with_an_earlier_error_is_an_error_not_incomplete() {
    let ReplParse::Error(diags) = repl("bark )\nif x:\n") else {
        panic!("a real error comes first");
    };
    assert_eq!(diags.len(), 1);
    assert!(matches!(repl("bark 1\nif x:\n"), ReplParse::Incomplete(_)));
}
