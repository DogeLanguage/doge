use super::*;
use crate::diagnostics::codes;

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
fn an_exponent_needs_digits_but_a_glued_keyword_still_splits() {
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
    let one = || TokenKind::Int(num_bigint::BigInt::from(1));
    assert_eq!(kinds("1else")[..2], [one(), TokenKind::Else]);
    assert_eq!(kinds("1if")[..2], [one(), TokenKind::If]);
    assert_eq!(
        kinds("1.5else")[..2],
        [TokenKind::Float(1.5), TokenKind::Else]
    );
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
        ("007", int(7)),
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
    assert_eq!(kinds("0x1for")[..2], [int(31), TokenKind::Or]);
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
    let StrSegment::Hole(hole) = &segments[0] else {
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
    let StrSegment::Hole(hole) = &segments[1] else {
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
    let StrSegment::Hole(hole) = &segments[0] else {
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
