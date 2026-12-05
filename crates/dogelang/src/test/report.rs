//! What `doge test` prints: a line per test as it finishes, then each failure in
//! full (its uncaught-error report and the output it captured), then the totals.

use std::process::ExitCode;

use super::{Case, Suite};
use crate::deps::Problem;
use crate::style::{self, Painter, Stream};
use crate::{Outcome, EXIT_FAILURE, EXIT_OK};

const PASS_HEADLINE: &str = "much wow. very pass.";
const FAIL_HEADLINE: &str = "very fail. much sad.";
const EMPTY_HEADLINE: &str = "very empty. much untested.";
const OUTPUT_LABEL: &str = "such output:";

/// The pass and fail marks: `✓`/`✗` where the terminal shows them, else
/// `ok`/`FAILED` ([`style::unicode`]).
pub struct Symbols {
    pass: String,
    fail: String,
    painter: Painter,
}

impl Symbols {
    pub fn for_stdout() -> Symbols {
        let painter = Painter::new(Stream::Stdout);
        let (pass, fail) = if style::unicode(Stream::Stdout) {
            ("✓", "✗")
        } else {
            ("ok", "FAILED")
        };
        Symbols {
            pass: painter.green(pass),
            fail: painter.red(fail),
            painter,
        }
    }

    pub fn print_result(&self, name: &str, passed: bool) {
        let mark = if passed { &self.pass } else { &self.fail };
        style::emit(&format!("  {mark} {name}\n"));
    }
}

/// Reports a file that failed to load now, on stderr; returns the plain text
/// for the JUnit report.
pub fn broken_file(problem: Problem) -> String {
    match problem {
        Problem::Diagnostics(diags) => {
            crate::eprint_diagnostics(&diags);
            diags.render()
        }
        Problem::Report(report) => {
            style::eprint_report(&report);
            report
        }
    }
}

/// Prints every failure and the totals. Exits `0` only when at least one test
/// ran and every test passed.
pub fn finish(suites: &[Suite], filter: Option<&str>, symbols: &Symbols) -> Outcome {
    let cases = || {
        suites
            .iter()
            .flat_map(|suite| suite.cases.iter().map(move |case| (suite, case)))
    };
    let passed = cases().filter(|(_, case)| case.failure.is_none()).count();
    let failed = cases().filter(|(_, case)| case.failure.is_some()).count()
        + suites.iter().filter(|suite| suite.broken.is_some()).count();
    let filtered: usize = suites.iter().map(|suite| suite.filtered).sum();

    if passed + failed == 0 {
        let detail = match filter {
            Some(text) if filtered > 0 => format!(
                "no test name contains {text}, so {}\n\n\
                 such fix: check the spelling, or run doge test without --filter",
                if filtered == 1 {
                    "the only test was left out".to_string()
                } else {
                    format!("all {filtered} tests were left out")
                }
            ),
            _ => "no tests found: a test is a top-level function that takes no arguments and \
                  whose name starts with `test`, in a file named test_*.doge"
                .to_string(),
        };
        style::eprint_report(&format!("{EMPTY_HEADLINE}\n\n  {detail}"));
        return Err(ExitCode::from(EXIT_FAILURE));
    }

    for (suite, case) in cases() {
        print_failure(suite, case, symbols.painter);
    }
    let left_out = if filtered > 0 {
        format!(", {filtered} filtered out")
    } else {
        String::new()
    };
    if failed == 0 {
        let headline = symbols.painter.green(PASS_HEADLINE);
        style::emit(&format!("\n{headline} {passed} passed{left_out}.\n"));
        return Ok(ExitCode::from(EXIT_OK));
    }
    let headline = symbols.painter.red(FAIL_HEADLINE);
    style::emit(&format!(
        "\n{headline} {passed} passed, {failed} failed{left_out}.\n"
    ));
    Err(ExitCode::from(EXIT_FAILURE))
}

fn print_failure(suite: &Suite, case: &Case, painter: Painter) {
    let Some(failure) = &case.failure else {
        return;
    };
    let mut text = format!(
        "\n{}\n{}",
        painter.bold(&format!("---- {} ({}) ----", case.name, suite.path)),
        failure.report_styled
    );
    if !case.output.is_empty() {
        text.push_str(OUTPUT_LABEL);
        text.push('\n');
        text.push_str(&case.output);
        if !case.output.ends_with('\n') {
            text.push('\n');
        }
    }
    style::emit(&text);
}
