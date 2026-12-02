//! Panics are Doge compiler bugs (the runtime never panics on a user-program
//! error), so a panic is reported as a bug in Doge's voice instead of Rust's
//! default `thread '…' panicked at …` dump.

use std::io::Write;

const ISSUES_URL: &str = "https://github.com/DogeLanguage/doge/issues";

/// Replace the default panic output with [`bug_report`] for the whole process,
/// including pup threads. Called first thing in every generated `main` and in the
/// `doge` binary.
pub fn report_panics_as_bugs() {
    std::panic::set_hook(Box::new(|info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("(no panic message)");
        let log = match info.location() {
            Some(at) => format!("{message} at {}:{}", at.file(), at.line()),
            None => message.to_string(),
        };
        let _ = std::io::stderr().write_all(bug_report(&log).as_bytes());
    }));
}

/// The bug report printed for a panic whose internal log is `log`.
pub fn bug_report(log: &str) -> String {
    let mut report = format!(
        "very bug. much sorry.\n\n  \
         doge crashed — this is a doge bug, not your script.\n  \
         pls report it at {ISSUES_URL} with this log:\n\n"
    );
    for line in log.lines() {
        report.push_str("    ");
        report.push_str(line);
        report.push('\n');
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_has_headline_blame_url_and_log() {
        let report = bug_report("index out of bounds at src/lib.rs:7");
        assert_eq!(
            report,
            "very bug. much sorry.\n\n  \
             doge crashed — this is a doge bug, not your script.\n  \
             pls report it at https://github.com/DogeLanguage/doge/issues with this log:\n\n    \
             index out of bounds at src/lib.rs:7\n"
        );
    }

    #[test]
    fn every_log_line_is_indented() {
        let report = bug_report("first\nsecond");
        assert!(report.ends_with("\n    first\n    second\n"), "{report}");
        assert!(!report.contains("panicked at"));
    }
}
