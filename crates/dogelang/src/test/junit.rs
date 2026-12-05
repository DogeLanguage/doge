//! `doge test --junit <file>`: the results as JUnit XML, the report format CI
//! services (GitHub Actions reporters, GitLab, Jenkins) read. One `<testsuite>`
//! per file; a file that failed to load is one `<testcase>` with an `<error>`.

use std::fmt::Write as _;
use std::path::Path;

use super::{Case, Suite};

/// Writes the report to `path`, replacing any file there.
pub fn write(path: &Path, suites: &[Suite]) -> Result<(), String> {
    crate::atomic_write::write(path, render(suites).as_bytes(), None)
        .map_err(|err| crate::paths::file_problem("write", path, &err))
}

fn render(suites: &[Suite]) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let (tests, failures, errors, time) = suites.iter().fold((0, 0, 0, 0.0), |acc, suite| {
        let (tests, failures, errors, time) = totals(suite);
        (
            acc.0 + tests,
            acc.1 + failures,
            acc.2 + errors,
            acc.3 + time,
        )
    });
    let _ = writeln!(
        out,
        "<testsuites name=\"doge test\" tests=\"{tests}\" failures=\"{failures}\" errors=\"{errors}\" time=\"{time:.3}\">"
    );
    for suite in suites {
        render_suite(&mut out, suite);
    }
    out.push_str("</testsuites>\n");
    out
}

/// Tests, failures, errors, and seconds. A failed assertion is a failure; any
/// other error, and a file that did not load, is an error, as JUnit tells them apart.
fn totals(suite: &Suite) -> (usize, usize, usize, f64) {
    let assertion = |case: &&Case| case.failure.as_ref().is_some_and(|f| f.kind == ASSERT_KIND);
    let failures = suite.cases.iter().filter(assertion).count();
    let failed = suite
        .cases
        .iter()
        .filter(|case| case.failure.is_some())
        .count();
    let broken = usize::from(suite.broken.is_some());
    // Not sum(): an empty f64 sum is -0.0, which prints as "-0.000".
    let time = suite
        .cases
        .iter()
        .fold(0.0, |total, case| total + case.seconds);
    (
        suite.cases.len() + broken,
        failures,
        failed - failures + broken,
        time,
    )
}

const ASSERT_KIND: &str = "AssertError";

fn render_suite(out: &mut String, suite: &Suite) {
    let (tests, failures, errors, time) = totals(suite);
    let path = escape(&suite.path);
    let _ = writeln!(
        out,
        "  <testsuite name=\"{path}\" tests=\"{tests}\" failures=\"{failures}\" errors=\"{errors}\" skipped=\"0\" time=\"{time:.3}\" file=\"{path}\">"
    );
    if let Some(report) = &suite.broken {
        let _ = writeln!(
            out,
            "    <testcase name=\"{path}\" classname=\"{path}\" file=\"{path}\" time=\"0.000\">\n      \
             <error message=\"the file did not load\" type=\"CompileError\">{}</error>\n    </testcase>",
            escape(report)
        );
    }
    for case in &suite.cases {
        let _ = write!(
            out,
            "    <testcase name=\"{}\" classname=\"{path}\" file=\"{path}\" line=\"{}\" time=\"{:.3}\"",
            escape(&case.name),
            case.line,
            case.seconds
        );
        if case.failure.is_none() && case.output.is_empty() {
            out.push_str("/>\n");
            continue;
        }
        out.push_str(">\n");
        if let Some(failure) = &case.failure {
            let element = if failure.kind == ASSERT_KIND {
                "failure"
            } else {
                "error"
            };
            let _ = writeln!(
                out,
                "      <{element} message=\"{}\" type=\"{}\">{}</{element}>",
                escape(&failure.message),
                failure.kind,
                escape(&failure.report)
            );
        }
        if !case.output.is_empty() {
            let _ = writeln!(
                out,
                "      <system-out>{}</system-out>",
                escape(&case.output)
            );
        }
        out.push_str("    </testcase>\n");
    }
    out.push_str("  </testsuite>\n");
}

/// Text safe in an XML attribute or element. A character XML 1.0 cannot carry
/// at all (most control characters, such as a colour escape) becomes U+FFFD.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => out.push('\u{FFFD}'),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::Failure;
    use super::*;

    fn case(name: &str, failure: Option<(&'static str, &str)>, output: &str) -> Case {
        Case {
            name: name.to_string(),
            line: 3,
            seconds: 0.25,
            failure: failure.map(|(kind, message)| Failure {
                kind: kind.to_string(),
                message: message.to_string(),
                report: format!("very error. much broken. ({kind})\n\n  t.doge:3:5\n"),
                report_styled: String::new(),
            }),
            output: output.to_string(),
        }
    }

    #[test]
    fn a_suite_renders_passes_failures_errors_and_output() {
        let suites = [
            Suite {
                path: "test_a.doge".to_string(),
                cases: vec![
                    case("test_ok", None, ""),
                    case(
                        "test_bad",
                        Some(("AssertError", "1 < 2 & \"x\"")),
                        "hi\x1b[0m\n",
                    ),
                    case("test_boom", Some(("KeyError", "no key")), ""),
                ],
                broken: None,
                filtered: 0,
            },
            Suite {
                path: "test_b.doge".to_string(),
                cases: Vec::new(),
                broken: Some("very unknown. <x>".to_string()),
                filtered: 0,
            },
        ];
        let xml = render(&suites);
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites name=\"doge test\" tests=\"4\" failures=\"1\" errors=\"2\" time=\"0.750\">"), "{xml}");
        assert!(xml.contains("<testcase name=\"test_ok\" classname=\"test_a.doge\" file=\"test_a.doge\" line=\"3\" time=\"0.250\"/>"), "{xml}");
        assert!(
            xml.contains("<failure message=\"1 &lt; 2 &amp; &quot;x&quot;\" type=\"AssertError\">"),
            "{xml}"
        );
        assert!(
            xml.contains("<error message=\"no key\" type=\"KeyError\">"),
            "{xml}"
        );
        assert!(
            xml.contains("<system-out>hi\u{FFFD}[0m\n</system-out>"),
            "{xml}"
        );
        assert!(xml.contains("<error message=\"the file did not load\" type=\"CompileError\">very unknown. &lt;x&gt;</error>"), "{xml}");
        assert!(
            xml.contains("<testsuite name=\"test_b.doge\" tests=\"1\" failures=\"0\" errors=\"1\" skipped=\"0\" time=\"0.000\""),
            "{xml}"
        );
        assert!(xml.ends_with("</testsuites>\n"));
    }
}
