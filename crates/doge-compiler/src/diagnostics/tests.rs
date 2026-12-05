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
         \"column\":4,\"offset\":3}}}],\"suggestion\":null}"
    );
}

#[test]
fn a_suggestion_renders_the_fixed_line_and_its_json() {
    let source = "if x = 1:\n";
    let eq = Span::on_line(1, 6, 5, 1, 1);
    let diag = Diagnostic::at(
        codes::FOREIGN_SYNTAX,
        "c.doge",
        &lines(source),
        eq,
        "a condition compares with ==",
    )
    .with_suggestion(&lines(source), eq, "==", "write ==");
    let expected = "\
very foreign. much syntax. (error E0213)

  c.doge:1:6
  1 | if x = 1:
    |      ^ a condition compares with ==

such fix: write ==
  1 | if x == 1:
    |      ~~
";
    assert_eq!(diag.render(), expected);
    assert!(diag.to_json().ends_with(
        "\"suggestion\":{\"message\":\"write ==\",\"range\":{\"start\":{\"line\":1,\"column\":6,\
         \"offset\":5},\"end\":{\"line\":1,\"column\":7,\"offset\":6}},\"replacement\":\"==\"}}"
    ));
}

fn numbered(count: usize, code: Code) -> Diagnostics {
    let source = "x\n".repeat(count);
    let lines = lines(&source);
    (1..=count as u32)
        .map(|line| {
            Diagnostic::at(
                code,
                "n.doge",
                &lines,
                Span::on_line(line, 1, 0, 1, 1),
                "no",
            )
        })
        .collect::<Vec<_>>()
        .into()
}

#[test]
fn a_report_stops_after_the_error_limit_and_counts_the_rest() {
    let mut diags = numbered(ERROR_LIMIT + 3, codes::UNKNOWN_NAME);
    diags.extend(numbered(2, codes::UNUSED_IMPORT).into_vec());
    let text = diags.render();
    assert_eq!(text.matches("(error E0301)").count(), ERROR_LIMIT);
    assert!(!text.contains("W0601"));
    assert!(text.ends_with(
        "very many. much more.\n\n  doge shows the first 20 errors; 3 more errors and 2 warnings are \
         not shown\n\nsuch fix: fix these first, or list every one with doge check --format json\n"
    ));
    assert_eq!(diags.to_json_lines().lines().count(), ERROR_LIMIT + 5);
    let under = numbered(ERROR_LIMIT, codes::UNKNOWN_NAME);
    assert!(!under.render().contains("very many"));
    assert_eq!(
        (under.error_count(), under.warning_count()),
        (ERROR_LIMIT, 0)
    );
}

#[test]
fn sorting_orders_by_file_then_position_and_drops_repeats() {
    let source = "a\nb\n";
    let at = |path: &str, line: u32| {
        let start = (line as usize - 1) * 2;
        Diagnostic::at(
            codes::UNKNOWN_NAME,
            path,
            &lines(source),
            Span::on_line(line, 1, start, 1, 1),
            "x",
        )
    };
    let mut diags = Diagnostics::from(vec![
        at("m.doge", 1),
        at("e.doge", 2),
        at("e.doge", 1),
        at("e.doge", 2),
    ]);
    diags.sort(|path| usize::from(path == "m.doge"));
    let order: Vec<(&str, u32)> = diags
        .iter()
        .map(|d| (d.path.as_str(), d.span.line))
        .collect();
    assert_eq!(order, [("e.doge", 1), ("e.doge", 2), ("m.doge", 1)]);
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
        let diags = match crate::load("index_example.doge", example) {
            Ok(program) => crate::check_program(&program),
            Err(diags) => diags,
        };
        let raised: Vec<&str> = diags.iter().map(|diag| diag.code.id).collect();
        assert!(
            !raised.is_empty() && raised.iter().all(|id| *id == code.id),
            "the {} example raises {raised:?}:\n{example}",
            code.id
        );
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

#[test]
fn an_io_problem_reads_in_plain_words_without_the_os_text() {
    use std::io::{Error, ErrorKind};
    assert_eq!(
        super::io_problem(&Error::from(ErrorKind::NotFound)),
        ("it does not exist", "check the path")
    );
    #[cfg(unix)]
    for code in [2, 13, 20, 21] {
        let (cause, fix) = super::io_problem(&Error::from_raw_os_error(code));
        assert_ne!(cause, "the operating system refused", "os error {code}");
        assert!(!fix.is_empty());
    }
}
