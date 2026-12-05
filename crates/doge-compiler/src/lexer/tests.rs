use super::*;
use crate::diagnostics::codes;

/// The tokens of a clean lex, or the first error.
fn lex(path: &str, source: &str) -> Result<Vec<Token>, Diagnostic> {
    let lexed = super::lex(path, source);
    match lexed.diags.into_iter().next() {
        Some(diag) => Err(diag),
        None => Ok(lexed.tokens),
    }
}

/// Every lexical error's code and message.
fn errors(source: &str) -> Vec<(&'static str, String)> {
    super::lex("test.doge", source)
        .diags
        .into_iter()
        .map(|d| (d.code.id, d.message.clone()))
        .collect()
}

fn kinds(source: &str) -> Vec<TokenKind> {
    lex("test.doge", source)
        .expect("expected clean lex")
        .into_iter()
        .map(|t| t.kind)
        .collect()
}

#[test]
fn indent_dedent_pairs_balance() {
    let toks = kinds("if x:\n    bark y\nwow\n");
    let indents = toks.iter().filter(|k| **k == TokenKind::Indent).count();
    let dedents = toks.iter().filter(|k| **k == TokenKind::Dedent).count();
    assert_eq!(indents, 1);
    assert_eq!(dedents, 1);
    assert_eq!(toks.last(), Some(&TokenKind::Eof));
}

#[test]
fn blank_and_comment_lines_do_not_dedent() {
    // The blank line and comment line inside the block must not emit Dedent.
    let toks = kinds("if x:\n    bark y\n\n    # still inside\n    bark z\nwow\n");
    let dedents = toks.iter().filter(|k| **k == TokenKind::Dedent).count();
    assert_eq!(dedents, 1); // only the real dedent before `wow`
}

#[test]
fn oh_no_fuses_into_one_token() {
    let toks = kinds("oh no err!\n");
    assert_eq!(toks[0], TokenKind::OhNo);
    assert_eq!(toks[1], TokenKind::Ident("err".into()));
    assert_eq!(toks[2], TokenKind::Bang);
}

#[test]
fn oh_alone_is_an_identifier() {
    let toks = kinds("oh = 1\n");
    assert_eq!(toks[0], TokenKind::Ident("oh".into()));
    assert_eq!(toks[1], TokenKind::Eq);
}

#[test]
fn tab_indent_is_an_error() {
    let err = lex("test.doge", "if x:\n\tbark y\n").unwrap_err();
    assert_eq!(err.headline(), "very tab. much confuse.");
    assert_eq!(err.span.line, 2);
    assert_eq!(err.span.col, 1);
}

#[test]
fn inconsistent_dedent_is_an_error() {
    // Dedent to a column that never opened a block.
    let err = lex("test.doge", "if x:\n        bark y\n    bark z\n").unwrap_err();
    assert_eq!(err.headline(), "very indent. much confuse.");
}

#[test]
fn brackets_suppress_newlines() {
    let toks = kinds("such xs = [\n    1,\n    2,\n]\n");
    // Exactly one Newline (after the closing bracket), no Indent/Dedent.
    assert_eq!(toks.iter().filter(|k| **k == TokenKind::Newline).count(), 1);
    assert_eq!(toks.iter().filter(|k| **k == TokenKind::Indent).count(), 0);
    assert_eq!(toks.iter().filter(|k| **k == TokenKind::Dedent).count(), 0);
}

#[test]
fn floordiv_lexes_before_div() {
    let toks = kinds("bark 7 // 2\n");
    assert!(toks.contains(&TokenKind::SlashSlash));
    assert!(!toks.contains(&TokenKind::Slash));
}

#[test]
fn float_needs_a_digit_after_the_dot() {
    let toks = kinds("bark 1.5\n");
    assert_eq!(toks[1], TokenKind::Float(1.5));
    // `1.foo` is Int then Dot then Ident, not a float.
    let toks = kinds("bark 1.foo\n");
    assert_eq!(toks[1], TokenKind::Int(num_bigint::BigInt::from(1)));
    assert_eq!(toks[2], TokenKind::Dot);
    assert_eq!(toks[3], TokenKind::Ident("foo".into()));
}

#[test]
fn an_exponent_makes_a_float() {
    for (source, value) in [
        ("1e300", 1e300),
        ("2.5e-3", 2.5e-3),
        ("1E5", 100_000.0),
        ("6.02e+23", 6.02e23),
        ("1e5", 100_000.0),
        ("1.0000000000000006e-10", 1.000_000_000_000_000_6e-10),
        ("5e-324", f64::from_bits(1)),
        ("1e-400", 0.0),
    ] {
        assert_eq!(kinds(source)[0], TokenKind::Float(value), "{source}");
    }
}

#[test]
fn an_exponent_needs_digits_and_a_glued_keyword_is_an_error() {
    for (source, text) in [
        ("1e", "1e"),
        ("1e+", "1e+"),
        ("1E-x", "1E-"),
        ("1.5e-x", "1.5e-"),
    ] {
        let err = lex("test.doge", source).unwrap_err();
        assert_eq!(err.code, codes::EXPONENT_WITHOUT_DIGITS, "{source}");
        assert_eq!(
            err.message,
            format!("`{text}` has an exponent with no digits")
        );
        assert_eq!((err.span.col, err.span.end_col), (1, 1 + text.len() as u32));
    }
    for (source, fixed) in [
        ("1else", "1 else"),
        ("1if", "1 if"),
        ("1.5else", "1.5 else"),
    ] {
        let err = lex("test.doge", source).unwrap_err();
        assert_eq!(err.code, codes::MALFORMED_NUMBER, "{source}");
        let fix = err.suggestion.as_ref().expect("a glued keyword gets a fix");
        assert_eq!(fix.replacement, fixed);
        assert_eq!(
            (fix.span.col, fix.span.end_col),
            (1, 1 + source.len() as u32)
        );
    }
}

#[test]
fn a_leading_zero_on_a_decimal_int_is_an_error_naming_both_readings() {
    let err = lex("test.doge", "bark 010\n").unwrap_err();
    assert_eq!(err.code, codes::LEADING_ZERO);
    assert_eq!(
        err.message,
        "`010` starts with 0, which doge does not read as octal"
    );
    assert_eq!(
        err.hint.as_deref(),
        Some("write 0o10 for an octal number, or 10 for the decimal number")
    );
    assert_eq!(
        lex("test.doge", "bark 09\n").unwrap_err().hint.as_deref(),
        Some("write 9 for the decimal number")
    );
    for fine in [
        "0", "00", "0_0", "0.5", "0e5", "00.5", "0x0f", "0o07", "0b01", "10",
    ] {
        assert!(lex("test.doge", fine).is_ok(), "{fine}");
    }
}

#[test]
fn digits_glued_to_a_name_are_one_malformed_number() {
    for (source, text, hint) in [
        ("9lives", "9lives", "start a name"),
        ("bark 1elsewhere", "1elsewhere", "start a name"),
        ("1.5x", "1.5x", "start a name"),
        ("1e5x", "1e5x", "start a name"),
        ("1_", "1_", "put a single _"),
        ("1__0", "1__0", "put a single _"),
        ("1_000_", "1_000_", "put a single _"),
        ("1e_5", "1e_5", "start a name"),
        ("0x", "0x", "a 0x number"),
        ("0xg", "0xg", "a 0x number"),
        ("0x_", "0x_", "a 0x number"),
        ("0b102", "0b102", "a 0b number"),
        ("0o8", "0o8", "a 0o number"),
        ("0xff_", "0xff_", "put a single _"),
    ] {
        let err = lex("test.doge", source).unwrap_err();
        assert_eq!(err.code, codes::MALFORMED_NUMBER, "{source}");
        assert_eq!(err.message, format!("`{text}` is not a number"), "{source}");
        assert!(
            err.hint.as_deref().is_some_and(|h| h.starts_with(hint)),
            "{source}: {:?}",
            err.hint
        );
        let start = source.find(text).unwrap() as u32;
        assert_eq!(
            (err.span.start, err.span.end),
            (start, start + text.len() as u32)
        );
    }
}

#[test]
fn based_and_underscored_literals_read_their_value() {
    let int = |n: i64| TokenKind::Int(num_bigint::BigInt::from(n));
    for (source, value) in [
        ("0xff", int(255)),
        ("0XFF", int(255)),
        ("0x_dead_beef", int(0xdead_beef)),
        ("0o755", int(0o755)),
        ("0O17", int(15)),
        ("0b1010", int(10)),
        ("0B1_0", int(2)),
        ("1_000_000", int(1_000_000)),
        ("1_000.000_5", TokenKind::Float(1000.0005)),
        ("1e1_0", TokenKind::Float(1e10)),
        ("2_5e-1", TokenKind::Float(2.5)),
    ] {
        assert_eq!(kinds(source)[0], value, "{source}");
    }
    let huge = format!("0x{}", "f".repeat(40));
    let TokenKind::Int(value) = &kinds(&huge)[0] else {
        panic!("expected an Int");
    };
    assert_eq!(value.bits(), 160);
    let glued = lex("test.doge", "0x1for").unwrap_err();
    assert_eq!(glued.code, codes::MALFORMED_NUMBER);
    assert_eq!(
        glued
            .suggestion
            .as_ref()
            .map(|fix| fix.replacement.as_str()),
        Some("0x1f or")
    );
    assert_eq!(
        kinds("1._5")[..3],
        [int(1), TokenKind::Dot, TokenKind::Ident("_5".into())]
    );
}

#[test]
fn a_long_float_literal_past_the_range_is_quoted_short() {
    let digits = "9".repeat(400);
    let err = lex("test.doge", &format!("bark {digits}e9\n")).unwrap_err();
    assert_eq!(err.code, codes::FLOAT_TOO_BIG);
    assert_eq!(
        err.hint.as_deref(),
        Some("write dec(\"9999999999…99999999e9\") with all 402 characters for an exact Decimal")
    );
    assert_eq!((err.span.col, err.span.end_col), (6, 408));
}

#[test]
fn an_exponent_literal_past_the_largest_float_is_an_error() {
    let err = lex("test.doge", "bark 1.5e400\n").unwrap_err();
    assert_eq!(err.headline(), "very float. much big.");
    assert_eq!((err.span.line, err.span.col), (1, 6));
    assert_eq!(
        err.hint.as_deref(),
        Some("write dec(\"1.5e400\") for an exact Decimal")
    );
}

#[test]
fn a_float_literal_past_the_largest_float_is_an_error() {
    let huge = format!("bark {}.5\n", "9".repeat(400));
    let err = lex("test.doge", &huge).unwrap_err();
    assert_eq!(err.headline(), "very float. much big.");
    assert_eq!((err.span.line, err.span.col), (1, 6));
    assert_eq!(
        err.message,
        "this Float is past the largest Float (about 1.8e308)"
    );
    assert_eq!(
        err.hint.as_deref(),
        Some("drop the fraction for an exact Int, or write dec(\"...\") for an exact Decimal")
    );
    let largest = format!("{}.0", f64::MAX);
    assert_eq!(kinds(&largest)[0], TokenKind::Float(f64::MAX));
    let tiny = format!("0.{}1", "0".repeat(400));
    assert_eq!(kinds(&tiny)[0], TokenKind::Float(0.0));
}

#[test]
fn string_escapes_and_unterminated() {
    let toks = kinds("bark \"a\\nb\\t\\\"c\"\n");
    assert_eq!(toks[1], TokenKind::Str("a\nb\t\"c".into()));

    let err = lex("test.doge", "bark \"open\n").unwrap_err();
    assert_eq!(err.headline(), "very string. much unfinished.");

    let bad = lex("test.doge", "bark \"a\\qb\"\n").unwrap_err();
    assert!(bad.message.contains("not an escape"));
}

#[test]
fn carriage_return_and_nul_escapes() {
    let toks = kinds("bark \"a\\r\\0b\"\n");
    assert_eq!(toks[1], TokenKind::Str("a\r\0b".into()));
}

#[test]
fn hex_escape_decodes_ascii() {
    let toks = kinds("bark \"\\x48\\x49\"\n");
    assert_eq!(toks[1], TokenKind::Str("HI".into()));
    let toks = kinds("bark \"\\x0d\\x0a\"\n");
    assert_eq!(toks[1], TokenKind::Str("\r\n".into()));
}

#[test]
fn bad_hex_escapes_are_errors() {
    let short = lex("test.doge", "bark \"\\x4\"\n").unwrap_err();
    assert_eq!(short.headline(), "very hex. much confuse.");
    let nonhex = lex("test.doge", "bark \"\\xzz\"\n").unwrap_err();
    assert_eq!(nonhex.headline(), "very hex. much confuse.");
    let high = lex("test.doge", "bark \"\\x80\"\n").unwrap_err();
    assert_eq!(high.headline(), "very hex. much confuse.");
}

#[test]
fn unicode_escape_decodes_scalar() {
    let toks = kinds("bark \"\\u{1f436}\"\n");
    assert_eq!(toks[1], TokenKind::Str("🐶".into()));
    let toks = kinds("bark \"\\u{41}z\"\n");
    assert_eq!(toks[1], TokenKind::Str("Az".into()));
}

#[test]
fn bad_unicode_escapes_are_errors() {
    for src in [
        "bark \"\\u{}\"\n",        // empty
        "bark \"\\uABCD\"\n",      // no brace
        "bark \"\\u{110000}\"\n",  // out of range
        "bark \"\\u{d800}\"\n",    // surrogate
        "bark \"\\u{1234567}\"\n", // too many digits
    ] {
        let err = lex("test.doge", src).unwrap_err();
        assert_eq!(err.headline(), "very unicode. much confuse.", "src: {src}");
    }
}

#[test]
fn unicode_escape_inside_interpolation_hole() {
    let toks = kinds("bark \"{f(\"\\u{7d}\")}\"\n");
    let TokenKind::StrInterp(segments) = &toks[1] else {
        panic!("expected StrInterp, got {:?}", toks[1]);
    };
    let StrSegment::Hole { tokens: hole, .. } = &segments[0] else {
        panic!("expected a hole");
    };
    assert_eq!(hole[0].kind, TokenKind::Ident("f".into()));
    assert_eq!(hole[2].kind, TokenKind::Str("}".into()));
}

#[test]
fn plain_string_stays_a_str() {
    let toks = kinds("bark \"much hello\"\n");
    assert_eq!(toks[1], TokenKind::Str("much hello".into()));
}

#[test]
fn interpolated_string_splits_into_segments() {
    let toks = kinds("bark \"hi {name}!\"\n");
    let TokenKind::StrInterp(segments) = &toks[1] else {
        panic!("expected StrInterp, got {:?}", toks[1]);
    };
    assert_eq!(segments.len(), 3);
    assert_eq!(segments[0], StrSegment::Lit("hi ".into()));
    let StrSegment::Hole { tokens: hole, .. } = &segments[1] else {
        panic!("expected a hole");
    };
    assert_eq!(hole[0].kind, TokenKind::Ident("name".into()));
    // The hole token keeps its real column (the `n` of `name`).
    assert_eq!(hole[0].span.col, 11);
    assert_eq!(segments[2], StrSegment::Lit("!".into()));
}

#[test]
fn hole_can_hold_a_nested_string() {
    let toks = kinds("bark \"{f(\"x\")}\"\n");
    let TokenKind::StrInterp(segments) = &toks[1] else {
        panic!("expected StrInterp");
    };
    let StrSegment::Hole { tokens: hole, .. } = &segments[0] else {
        panic!("expected a hole");
    };
    // The hole's own token stream carries no Eof.
    assert_eq!(hole[0].kind, TokenKind::Ident("f".into()));
    assert_eq!(hole[1].kind, TokenKind::LParen);
    assert_eq!(hole[2].kind, TokenKind::Str("x".into()));
    assert_eq!(hole[3].kind, TokenKind::RParen);
}

#[test]
fn escaped_brace_is_a_literal_not_a_hole() {
    let toks = kinds("bark \"\\{name}\"\n");
    assert_eq!(toks[1], TokenKind::Str("{name}".into()));
}

#[test]
fn bare_close_brace_is_literal() {
    let toks = kinds("bark \"a } b\"\n");
    assert_eq!(toks[1], TokenKind::Str("a } b".into()));
}

#[test]
fn unclosed_hole_is_an_error() {
    let err = lex("test.doge", "bark \"oops {1 + 2\"\n").unwrap_err();
    assert_eq!(err.headline(), "very hole. much open.");
}

#[test]
fn empty_hole_is_an_error() {
    let err = lex("test.doge", "bark \"empty {}\"\n").unwrap_err();
    assert_eq!(err.headline(), "very empty. much hole.");
    let err = lex("test.doge", "bark \"empty {   }\"\n").unwrap_err();
    assert_eq!(err.headline(), "very empty. much hole.");
}

#[test]
fn a_huge_int_literal_lexes_at_full_width() {
    let digits = "99999999999999999999999";
    let toks = kinds(&format!("bark {digits}\n"));
    assert!(toks.contains(&TokenKind::Int(
        digits.parse::<num_bigint::BigInt>().unwrap()
    )));
}

#[test]
fn unknown_character_is_an_error() {
    let err = lex("test.doge", "bark @x\n").unwrap_err();
    assert!(err.message.contains('@'));
}

#[test]
fn new_operators_lex_longest_match_first() {
    use crate::ast::BinOp;
    // `**` and `**=` must win over `*`; `<<`/`>>` over `<`/`>`.
    let toks = kinds("a ** b\nc **= d\ne << f\ng >>= h\ni & j | k ^ ~l\n");
    assert!(toks.contains(&TokenKind::StarStar));
    assert!(toks.contains(&TokenKind::AugAssign(BinOp::Pow)));
    assert!(toks.contains(&TokenKind::Shl));
    assert!(toks.contains(&TokenKind::AugAssign(BinOp::Shr)));
    assert!(toks.contains(&TokenKind::Amp));
    assert!(toks.contains(&TokenKind::Pipe));
    assert!(toks.contains(&TokenKind::Caret));
    assert!(toks.contains(&TokenKind::Tilde));
    // A lone `*` is still a Star, not swallowed by the `**` rule.
    assert!(kinds("a * b\n").contains(&TokenKind::Star));
}

#[test]
fn augmented_assignment_operators_lex() {
    use crate::ast::BinOp;
    let toks = kinds("x += 1\ny //= 2\nz |= 3\n");
    assert!(toks.contains(&TokenKind::AugAssign(BinOp::Add)));
    assert!(toks.contains(&TokenKind::AugAssign(BinOp::FloorDiv)));
    assert!(toks.contains(&TokenKind::AugAssign(BinOp::BitOr)));
}

#[test]
fn unclosed_bracket_is_an_error() {
    let err = lex("test.doge", "such xs = [1, 2\n").unwrap_err();
    assert_eq!(err.headline(), "very open. much bracket.");
}

/// The literal text a lexed string means, holes rendered as `{…}` of their own text.
fn string_text(segments: &[StrSegment]) -> String {
    segments
        .iter()
        .map(|segment| match segment {
            StrSegment::Lit(text) => text.clone(),
            StrSegment::Hole { tokens, .. } => match &tokens[0].kind {
                TokenKind::Str(inner) => format!("{{{inner}}}"),
                TokenKind::StrInterp(inner) => format!("{{{}}}", string_text(inner)),
                other => format!("{{{other:?}}}"),
            },
        })
        .collect()
}

#[test]
fn escapes_lex_in_strings_nested_holes_deep() {
    for (source, text) in [
        (r#""{"{"q\"q"}"}""#, "{{q\"q}}"),
        (r#""{"{"\{"}"}""#, "{{{}}"),
        (r#""a{"b{"c{"d\"e\}"}"}"}""#, "a{b{c{d\"e}}}}"),
        (r#""{"}"}""#, "{}}"),
    ] {
        let toks = kinds(&format!("bark {source}\n"));
        let TokenKind::StrInterp(segments) = &toks[1] else {
            panic!("{source} should lex as one interpolated string: {toks:?}");
        };
        assert_eq!(string_text(segments), text, "{source}");
    }
}

#[test]
fn holes_nested_past_the_limit_are_reported_not_recursed() {
    let depth = crate::parser::MAX_NESTING + 5;
    let source = format!("bark {}1{}\n", "\"{".repeat(depth), "}\"".repeat(depth));
    let codes_found: Vec<&str> = errors(&source).into_iter().map(|(code, _)| code).collect();
    assert_eq!(codes_found, ["E0212"]);
}

#[test]
fn every_lexical_error_is_reported_and_lexing_goes_on() {
    let found = errors("bark 1 @ 2\nbark \"\\q\"\nbark 9lives\nbark \"open\nbark 1\n");
    let codes_found: Vec<&str> = found.iter().map(|(code, _)| *code).collect();
    assert_eq!(codes_found, ["E0101", "E0106", "E0112", "E0105"]);
    let lexed = super::lex("test.doge", "bark \"\\q\" + \"ok\"\n");
    assert_eq!(lexed.tokens[1].kind, TokenKind::Str(String::new()));
    assert_eq!(lexed.tokens[3].kind, TokenKind::Str("ok".into()));
}

#[test]
fn one_tab_error_counts_every_tab_indented_line() {
    let found = errors("if x:\n\tbark 1\n\tbark 2\n\tbark 3\n");
    assert_eq!(
        found,
        [(
            "E0102",
            "tabs cannot be used to indent, and 3 lines here start with one".to_string()
        )]
    );
}

#[test]
fn foreign_operators_are_reported_and_read_as_doge() {
    let lexed = super::lex("test.doge", "a && b || c === d !== e;\n");
    let kinds: Vec<&TokenKind> = lexed.tokens.iter().map(|t| &t.kind).collect();
    let ident = |name: &str| TokenKind::Ident(name.into());
    assert_eq!(
        kinds,
        [
            &ident("a"),
            &TokenKind::And,
            &ident("b"),
            &TokenKind::Or,
            &ident("c"),
            &TokenKind::EqEq,
            &ident("d"),
            &TokenKind::NotEq,
            &ident("e"),
            &TokenKind::Newline,
            &TokenKind::Eof,
        ]
    );
    let fixes: Vec<&str> = lexed
        .diags
        .iter()
        .map(|d| d.suggestion.as_ref().map_or("", |s| s.replacement.as_str()))
        .collect();
    assert_eq!(fixes, ["and", "or", "==", "!=", ""]);
    assert!(lexed.poisoned_lines.is_empty());
    let glued = super::lex("test.doge", "a&&b\n");
    assert_eq!(
        glued.diags[0]
            .suggestion
            .as_ref()
            .map(|s| s.replacement.as_str()),
        Some(" and ")
    );
}

#[test]
fn a_semicolon_between_statements_ends_the_first() {
    let lexed = super::lex("test.doge", "bark 1; bark 2\n");
    let newlines = lexed
        .tokens
        .iter()
        .filter(|t| t.kind == TokenKind::Newline)
        .count();
    assert_eq!(newlines, 2);
    assert_eq!(
        lexed.diags[0].hint.as_deref(),
        Some("put each statement on its own line")
    );
}

#[test]
fn report_lines_drop_every_comment_but_keep_hashes_in_strings() {
    let source = "# heading\nsuch x = 1  # trailing\nbark(\"# {x} kept\")\n\tsuch y = 2\r\nwow";
    assert_eq!(
        report_lines(source),
        [
            "",
            "such x = 1",
            "bark(\"# {x} kept\")",
            "\tsuch y = 2",
            "wow"
        ]
    );
}

#[test]
fn a_raw_string_keeps_every_character() {
    assert_eq!(
        kinds(r#"bark r"\d{3}-\d{4} C:\dogs\{kabosu}""#)[1],
        TokenKind::Str(r"\d{3}-\d{4} C:\dogs\{kabosu}".into())
    );
    let toks = lex("test.doge", "bark r\"\"\n").expect("an empty raw string");
    assert_eq!(toks[1].kind, TokenKind::Str(String::new()));
    assert_eq!((toks[1].span.col, toks[1].span.end_col), (6, 9));
    assert_eq!(
        kinds("such r = 1\nbark r\n")[1],
        TokenKind::Ident("r".into())
    );
    assert_eq!(
        errors("bark r\"open\n"),
        [("E0105", "this raw string never closes".to_string())]
    );
}

/// The one string token of a clean lex of `source`.
fn only_string(source: &str) -> TokenKind {
    lex("test.doge", source)
        .expect("expected clean lex")
        .into_iter()
        .find(|t| matches!(t.kind, TokenKind::Str(_) | TokenKind::StrInterp(_)))
        .expect("a string token")
        .kind
}

#[test]
fn a_multiline_string_drops_the_closing_indentation() {
    let source =
        "such s = \"\"\"\n    much {name},\n\n      indented \\t\"q\" # no comment\n    \"\"\"\n";
    let TokenKind::StrInterp(segments) = only_string(source) else {
        panic!("a hole makes an interpolated string");
    };
    assert_eq!(
        string_text(&segments),
        "much {Ident(\"name\")},\n\n  indented \t\"q\" # no comment"
    );
    assert_eq!(
        only_string("bark r\"\"\"\n  \\d{3}\n  \"\"\"\n"),
        TokenKind::Str(r"\d{3}".into())
    );
    assert_eq!(
        only_string("bark \"\"\"\n\"\"\"\n"),
        TokenKind::Str(String::new())
    );
    assert_eq!(
        only_string("bark \"\"\"\n  a\n\n  \"\"\"\n"),
        TokenKind::Str("a\n".into())
    );
}

#[test]
fn code_goes_on_after_a_closing_triple_quote() {
    let toks = kinds("if x:\n    bark(\"\"\"\n        a\n        \"\"\".upper())\nwow\n");
    assert_eq!(
        toks,
        [
            TokenKind::If,
            TokenKind::Ident("x".into()),
            TokenKind::Colon,
            TokenKind::Newline,
            TokenKind::Indent,
            TokenKind::Bark,
            TokenKind::LParen,
            TokenKind::Str("a".into()),
            TokenKind::Dot,
            TokenKind::Ident("upper".into()),
            TokenKind::LParen,
            TokenKind::RParen,
            TokenKind::RParen,
            TokenKind::Newline,
            TokenKind::Dedent,
            TokenKind::Wow,
            TokenKind::Newline,
            TokenKind::Eof,
        ]
    );
    let spanned = lex("test.doge", "bark \"\"\"\n  {x}\n  \"\"\"\n").expect("clean");
    assert_eq!(
        (
            spanned[1].span.line,
            spanned[1].span.end_line,
            spanned[1].span.end_col
        ),
        (1, 3, 6)
    );
    let TokenKind::StrInterp(segments) = &spanned[1].kind else {
        panic!("a hole makes an interpolated string");
    };
    let StrSegment::Hole { tokens, .. } = &segments[0] else {
        panic!("the hole comes first");
    };
    assert_eq!((tokens[0].span.line, tokens[0].span.col), (2, 4));
}

#[test]
fn multiline_mistakes_are_reported() {
    assert_eq!(
        errors("bark \"\"\"text\"\"\"\n"),
        [(
            "E0115",
            "text after an opening \"\"\" is not allowed".to_string()
        )]
    );
    assert_eq!(
        errors("bark \"\"\"\n    a\n  b\n    \"\"\"\n"),
        [(
            "E0116",
            "this line is indented less than the closing \"\"\"".to_string()
        )]
    );
    assert_eq!(
        errors("bark \"\"\"\n  a\n"),
        [("E0105", "this multiline string never closes".to_string())]
    );
    assert_eq!(
        errors("bark \"{\"\"\" \"\"\"}\"\n")[0].0,
        "E0115",
        "a multiline string cannot open inside a hole"
    );
}

/// The format spec of the first hole of the one string in `source`.
fn first_spec(source: &str) -> Option<String> {
    let TokenKind::StrInterp(segments) = only_string(source) else {
        panic!("expected an interpolated string");
    };
    segments.iter().find_map(|segment| match segment {
        StrSegment::Hole { spec, .. } => Some(spec.map(|spec| spec.to_string())),
        StrSegment::Lit(_) => None,
    })?
}

#[test]
fn the_first_colon_outside_brackets_and_strings_starts_a_spec() {
    assert_eq!(
        first_spec(r#"bark "{price:,.2f}""#).as_deref(),
        Some(",.2f")
    );
    assert_eq!(first_spec(r#"bark "{xs[1:2]}""#), None);
    assert_eq!(first_spec(r#"bark "{ {1: 2}[1] }""#), None);
    assert_eq!(first_spec(r#"bark "{f(a, "b:c")}""#), None);
    assert_eq!(first_spec(r#"bark "{xs[1:2]:>5}""#).as_deref(), Some(">5"));
    assert_eq!(
        first_spec(r#"bark "{"{1:03}":*^9}""#).as_deref(),
        Some("*^9")
    );
    assert_eq!(first_spec(r#"bark "{1:"^5}""#).as_deref(), Some("\"^5"));
    assert_eq!(first_spec(r#"bark "{1::<5}""#).as_deref(), Some(":<5"));
    let toks = lex("test.doge", r#"bark "{x:>6}""#).expect("clean");
    let TokenKind::StrInterp(segments) = &toks[1].kind else {
        panic!("expected an interpolated string");
    };
    let StrSegment::Hole { tokens, spec } = &segments[0] else {
        panic!("the hole comes first");
    };
    assert_eq!(tokens.len(), 1, "the spec is not lexed as code");
    let spec = spec.expect("a spec");
    assert_eq!((spec.span.col, spec.span.end_col), (10, 12));
}

#[test]
fn a_hole_with_only_a_spec_is_empty() {
    assert_eq!(
        errors(r#"bark "{:>5}""#),
        [("E0109", "this {} has nothing to show".to_string())]
    );
}

#[test]
fn a_question_mark_points_at_the_doge_conditional() {
    let lexed = super::lex("test.doge", "bark x ? 1 : 2\n");
    let hint = lexed.diags[0].hint.clone().unwrap_or_default();
    assert!(hint.contains("if") && hint.contains("else"), "{hint}");
}
