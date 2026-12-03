use std::collections::HashSet;

use super::*;

fn lines(source: &str) -> Vec<String> {
    split_source_lines(source)
}

#[test]
fn render_shows_code_location_range_and_hint() {
    let source = "such name = \"doge\"\nbark nmae\nwow\n";
    let diag = Diagnostic::at(
        codes::UNKNOWN_NAME,
        "examples/hello.doge",
        &lines(source),
        Span::on_line(2, 6, 24, 4, 4),
        "doge does not know the name nmae",
    )
    .with_hint("declare it first: such nmae = …");

    let expected = "\
very unknown. much name. (error E0301)

  examples/hello.doge:2:6
  2 | bark nmae
    |      ^^^^ doge does not know the name nmae

such fix: declare it first: such nmae = …
";
    assert_eq!(diag.render(), expected);
}

#[test]
fn labels_render_in_line_order_with_their_own_underline() {
    let source = "such greet:\n    return 1\nwow\nsuch greet:\n    return 2\nwow\n";
    let diag = Diagnostic::at(
        codes::DUPLICATE_NAME,
        "dup.doge",
        &lines(source),
        Span::on_line(4, 1, 31, 10, 10),
        "greet is already defined",
    )
    .with_label(
        &lines(source),
        Span::on_line(1, 1, 0, 10, 10),
        "first defined here",
    );

    let expected = "\
very twice. much name. (error E0302)

  dup.doge:4:1
  1 | such greet:
    | ---------- first defined here
  4 | such greet:
    | ^^^^^^^^^^ greet is already defined
";
    assert_eq!(diag.render(), expected);
}

#[test]
fn the_gutter_widens_for_long_line_numbers() {
    let mut source = "\n".repeat(99);
    source.push_str("bark x\n");
    let diag = Diagnostic::at(
        codes::UNKNOWN_NAME,
        "f.doge",
        &lines(&source),
        Span::on_line(100, 6, 104, 1, 1),
        "doge does not know the name x",
    )
    .with_label(&lines(&source), Span::on_line(9, 1, 8, 0, 0), "note");
    let rendered = diag.render();
    assert!(rendered.contains("\n    9 |\n"), "{rendered}");
    assert!(rendered.contains("\n  100 | bark x\n"), "{rendered}");
    assert!(rendered.contains("\n      |      ^ doge"), "{rendered}");
}

#[test]
fn a_file_level_diagnostic_shows_no_source_line() {
    let diag = Diagnostic::new(
        codes::MANIFEST_INVALID,
        "proj/doge.toml",
        Span::default(),
        "",
        "doge could not read the manifest: not found",
    )
    .with_hint("every project has a doge.toml at its root");
    assert_eq!(
        diag.render(),
        "very manifest. much confuse. (error E0701)\n\n  proj/doge.toml\n  doge could not read \
         the manifest: not found\n\nsuch fix: every project has a doge.toml at its root\n"
    );
    assert!(diag.to_json().contains("\"range\":null"));
}

#[test]
fn colour_wraps_only_the_headline_underlines_and_hint() {
    let source = "bark x\n";
    let diag = Diagnostic::at(
        codes::UNKNOWN_NAME,
        "f.doge",
        &lines(source),
        Span::on_line(1, 6, 5, 1, 1),
        "unknown",
    )
    .with_hint("fix it");
    let styled = diag.render_styled(true);
    assert!(styled.starts_with("\x1b[1;31mvery unknown. much name. (error E0301)\x1b[0m"));
    assert!(styled.contains("  1 | bark x\n"));
    assert!(styled.contains("\x1b[1;31m^ unknown\x1b[0m"));
    assert!(styled.contains("\x1b[1;32msuch fix:\x1b[0m fix it"));
    assert!(!diag.render().contains('\x1b'));
}

#[test]
fn json_carries_code_severity_ranges_and_labels() {
    let source = "f(a = 1, a = 2)\n";
    let diag = Diagnostic::at(
        codes::KEYWORD_REPEAT,
        "k.doge",
        &lines(source),
        Span::on_line(1, 10, 9, 1, 1),
        "keyword argument a is given twice",
    )
    .with_label(
        &lines(source),
        Span::on_line(1, 3, 2, 1, 1),
        "first given here",
    )
    .with_hint("pass each keyword argument once");
    assert_eq!(
        diag.to_json(),
        "{\"code\":\"E0406\",\"severity\":\"error\",\"headline\":\"very keyword. much repeat.\",\
         \"message\":\"keyword argument a is given twice\",\"hint\":\"pass each keyword argument \
         once\",\"file\":\"k.doge\",\"range\":{\"start\":{\"line\":1,\"column\":10,\"offset\":9},\
         \"end\":{\"line\":1,\"column\":11,\"offset\":10}},\"labels\":[{\"message\":\"first given \
         here\",\"range\":{\"start\":{\"line\":1,\"column\":3,\"offset\":2},\"end\":{\"line\":1,\
         \"column\":4,\"offset\":3}}}]}"
    );
}

#[test]
fn every_code_is_unique_and_well_formed() {
    let mut seen = HashSet::new();
    for code in codes::ALL {
        assert!(seen.insert(code.id), "{} is registered twice", code.id);
        let digits = &code.id[1..];
        assert!(
            code.id.len() == 5 && digits.bytes().all(|b| b.is_ascii_digit()),
            "{} is not a letter and four digits",
            code.id
        );
        let expected = if code.id.starts_with('W') {
            Severity::Warning
        } else {
            Severity::Error
        };
        assert_eq!(code.severity, expected, "{}", code.id);
        assert!(code.headline.starts_with("very "), "{}", code.id);
    }
}

#[test]
fn line_span_covers_a_line_without_its_indentation() {
    let source = "[package]\r\n  name = 1  \nlast";
    let span = line_span(source, 2);
    assert_eq!((span.line, span.col, span.end_col), (2, 3, 11));
    assert_eq!(&source[span.start as usize..span.end as usize], "name = 1");
    let past = line_span(source, 9);
    assert_eq!((past.line, past.col, past.start), (3, 5, 28));
}

#[test]
fn a_source_line_report_underlines_the_whole_statement() {
    let source = "such x = 1\n\tamaze x == 2, \"漢\"\n";
    assert_eq!(
        render_source_line("t.doge", source, 2, false),
        "  t.doge:2\n  2 |     amaze x == 2, \"漢\"\n    |     ^^^^^^^^^^^^^^^^^^\n"
    );
    assert!(render_source_line("t.doge", source, 9, false).starts_with("  t.doge:9\n  9 |\n"));
}

#[test]
fn arity_phrase_reads_exact_optional_range_and_variadic() {
    assert_eq!(arity_phrase(1, Some(1)), "1 argument");
    assert_eq!(arity_phrase(2, Some(2)), "2 arguments");
    assert_eq!(arity_phrase(1, Some(2)), "1 or 2 arguments");
    assert_eq!(arity_phrase(1, Some(3)), "1 to 3 arguments");
    assert_eq!(arity_phrase(1, None), "at least 1 argument");
    assert_eq!(arity_phrase(0, None), "at least 0 arguments");
}

/// Index examples that cannot run as written: the shape of a 200-deep nesting,
/// and an import of the main script, which needs the file on disk.
const INDEX_EXAMPLES_NOT_RUN: &[&str] = &["E0212", "E0602"];

#[test]
fn every_index_entry_names_its_headline_and_its_example_raises_its_code() {
    for code in codes::ALL {
        let entry = explain(code.id).unwrap_or_else(|| panic!("{} has no index entry", code.id));
        assert!(
            entry.contains(&format!("Headline: `{}`", code.headline)),
            "the {} entry should name its headline {:?}",
            code.id,
            code.headline
        );
        let Some((_, rest)) = entry.split_once("```doge\n") else {
            continue;
        };
        if INDEX_EXAMPLES_NOT_RUN.contains(&code.id) {
            continue;
        }
        let example = rest.split("```").next().unwrap_or_default();
        let outcome = crate::load("index_example.doge", example)
            .and_then(|program| crate::check_program(&program));
        let raised = outcome.err().map(|diag| diag.code.id);
        assert_eq!(raised, Some(code.id), "the {} example:\n{example}", code.id);
    }
}

#[test]
fn explain_finds_codes_in_any_case_and_runtime_kinds() {
    let entry = explain("e0301").expect("E0301 is indexed");
    assert!(entry.starts_with("E0301: unknown name\n\nHeadline: `very unknown. much name.`"));
    assert!(!entry.contains("E0302"));
    assert!(explain("ValueError").is_some_and(|e| e.starts_with("ValueError\n")));
    assert_eq!(explain("E9999"), None);
    assert_eq!(explain(""), None);
}
