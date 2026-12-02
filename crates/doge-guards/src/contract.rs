//! Shared plumbing for the contract tests: comparing a doc's list with the code's and failing
//! with the fix.

use std::collections::BTreeSet;

/// A sorted set of owned names.
pub fn names(items: impl IntoIterator<Item = impl Into<String>>) -> BTreeSet<String> {
    items.into_iter().map(Into::into).collect()
}

/// `None` when the doc lists exactly what the code has; otherwise what is missing and extra.
pub fn set_diff(what: &str, doc: &BTreeSet<String>, code: &BTreeSet<String>) -> Option<String> {
    (doc != code).then(|| {
        format!(
            "{what}: missing {:?}, not in the code {:?}",
            code.difference(doc).collect::<Vec<_>>(),
            doc.difference(code).collect::<Vec<_>>()
        )
    })
}

/// Fails with every problem, one per line, followed by the fix.
pub fn fail_unless(problems: Vec<String>, fix: &str) {
    assert!(
        problems.is_empty(),
        "{}\n\n{fix}",
        problems
            .iter()
            .map(|problem| format!("  - {problem}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_diff_names_both_directions() {
        let doc = names(["a", "b"]);
        let code = names(["b", "c"]);
        assert_eq!(set_diff("x", &doc, &doc), None);
        assert_eq!(
            set_diff("x", &doc, &code).as_deref(),
            Some("x: missing [\"c\"], not in the code [\"a\"]")
        );
    }

    #[test]
    #[should_panic(expected = "  - one\n\nfix it")]
    fn fail_unless_lists_problems_then_the_fix() {
        fail_unless(vec!["one".to_string()], "fix it");
    }
}
