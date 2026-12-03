use std::collections::HashSet;
use std::ops::Deref;

use super::{Diagnostic, Severity};

/// How many errors a text report shows before it stops and counts the rest, the
/// default of clang's `-ferror-limit`. JSON output and the language server get
/// every diagnostic.
pub const ERROR_LIMIT: usize = 20;

/// Every diagnostic one front-end run found, errors and warnings, in report
/// order: by file (the entry first, then modules in the order they load), then
/// by position. Code is generated only when [`Diagnostics::has_errors`] is false.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Diagnostics(Vec<Diagnostic>);

impl Diagnostics {
    pub fn new() -> Diagnostics {
        Diagnostics::default()
    }

    pub fn has_errors(&self) -> bool {
        self.error_count() > 0
    }

    pub fn error_count(&self) -> usize {
        self.count(Severity::Error)
    }

    pub fn warning_count(&self) -> usize {
        self.count(Severity::Warning)
    }

    fn count(&self, severity: Severity) -> usize {
        self.0.iter().filter(|d| d.severity() == severity).count()
    }

    /// `Err` holding every diagnostic when any is an error, else `Ok` with the
    /// warnings.
    pub fn into_result(self) -> Result<Diagnostics, Diagnostics> {
        if self.has_errors() {
            Err(self)
        } else {
            Ok(self)
        }
    }

    pub fn into_vec(self) -> Vec<Diagnostic> {
        self.0
    }

    pub(crate) fn push(&mut self, diag: Diagnostic) {
        self.0.push(diag);
    }

    pub(crate) fn retain(&mut self, keep: impl FnMut(&Diagnostic) -> bool) {
        self.0.retain(keep);
    }

    pub(crate) fn extend(&mut self, other: impl IntoIterator<Item = Diagnostic>) {
        self.0.extend(other);
    }

    /// Put the list in report order, `rank` giving each file's place, and drop a
    /// repeat of the same code at the same range.
    pub(crate) fn sort(&mut self, rank: impl Fn(&str) -> usize) {
        self.0
            .sort_by_key(|d| (rank(&d.path), d.span.line, d.span.col));
        let mut seen = HashSet::new();
        self.0
            .retain(|d| seen.insert((d.path.clone(), d.span.start, d.span.end, d.code.id)));
    }

    /// Every diagnostic as plain text, the form fixtures compare.
    pub fn render(&self) -> String {
        self.render_styled(false)
    }

    /// Every diagnostic in [`Diagnostic::render_styled`] form, a blank line
    /// apart. Past [`ERROR_LIMIT`] errors the report stops with a note counting
    /// what it left out.
    pub fn render_styled(&self, color: bool) -> String {
        let mut out = String::new();
        let mut shown_errors = 0;
        let (mut hidden_errors, mut hidden_warnings) = (0, 0);
        for diag in &self.0 {
            let error = diag.severity() == Severity::Error;
            if shown_errors == ERROR_LIMIT {
                if error {
                    hidden_errors += 1;
                } else {
                    hidden_warnings += 1;
                }
                continue;
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&diag.render_styled(color));
            shown_errors += usize::from(error);
        }
        if hidden_errors + hidden_warnings > 0 {
            out.push_str(&format!(
                "\nvery many. much more.\n\n  doge shows the first {ERROR_LIMIT} errors; {} not shown\n\n\
                 such fix: fix these first, or list every one with doge check --format json\n",
                counted(hidden_errors, hidden_warnings)
            ));
        }
        out
    }

    /// One JSON line per diagnostic ([`Diagnostic::to_json`]), every one of them.
    pub fn to_json_lines(&self) -> String {
        self.0.iter().map(|d| d.to_json() + "\n").collect()
    }
}

/// `7 more errors and 2 warnings are`, leaving out a zero count.
fn counted(errors: usize, warnings: usize) -> String {
    let noun = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let parts: Vec<String> = [
        (errors > 0).then(|| noun(errors, "more error", "more errors")),
        (warnings > 0).then(|| noun(warnings, "warning", "warnings")),
    ]
    .into_iter()
    .flatten()
    .collect();
    let verb = if errors + warnings == 1 { "is" } else { "are" };
    format!("{} {verb}", parts.join(" and "))
}

impl Deref for Diagnostics {
    type Target = [Diagnostic];

    fn deref(&self) -> &[Diagnostic] {
        &self.0
    }
}

impl From<Diagnostic> for Diagnostics {
    fn from(diag: Diagnostic) -> Diagnostics {
        Diagnostics(vec![diag])
    }
}

impl From<Vec<Diagnostic>> for Diagnostics {
    fn from(list: Vec<Diagnostic>) -> Diagnostics {
        Diagnostics(list)
    }
}

impl IntoIterator for Diagnostics {
    type Item = Diagnostic;
    type IntoIter = std::vec::IntoIter<Diagnostic>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'a> IntoIterator for &'a Diagnostics {
    type Item = &'a Diagnostic;
    type IntoIter = std::slice::Iter<'a, Diagnostic>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}
