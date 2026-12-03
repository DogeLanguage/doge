//! The runtime never panics on a user-program error, so any panic is a Doge
//! bug, reported in Doge's voice instead of Rust's default panic dump.

use std::io::Write;

const ISSUES_URL: &str = "https://github.com/DogeLanguage/doge/issues";

/// Covers the whole process, including pup threads. Called first thing in every
/// generated `main` and in the `doge` binary.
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
        crate::stdout::flush_if_free();
        let _ = std::io::stderr().write_all(bug_report(&log).as_bytes());
    }));
}

/// The doge version and the platform it was built for (CPU, OS, and C library), so a report
/// pins down the build that crashed.
fn build() -> String {
    let libc = if cfg!(target_env = "gnu") {
        "-gnu"
    } else if cfg!(target_env = "musl") {
        "-musl"
    } else if cfg!(target_env = "msvc") {
        "-msvc"
    } else {
        ""
    };
    format!(
        "doge {} ({}-{}{libc})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS
    )
}

pub fn bug_report(log: &str) -> String {
    let mut report = format!(
        "very bug. much sorry.\n\n  \
         doge crashed. this is a doge bug, not your script.\n  \
         pls report it at {ISSUES_URL} with this log:\n\n    {}\n",
        build()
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
    fn report_has_headline_blame_url_build_and_log() {
        let report = bug_report("index out of bounds at src/lib.rs:7");
        assert_eq!(
            report,
            format!(
                "very bug. much sorry.\n\n  \
                 doge crashed. this is a doge bug, not your script.\n  \
                 pls report it at https://github.com/DogeLanguage/doge/issues with this log:\n\n    \
                 {}\n    \
                 index out of bounds at src/lib.rs:7\n",
                build()
            )
        );
    }

    #[test]
    fn build_names_the_version_cpu_and_os() {
        let platform = format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS);
        let build = build();
        assert!(
            build.starts_with(&format!("doge {} ({platform}", env!("CARGO_PKG_VERSION"))),
            "{build}"
        );
        assert!(build.ends_with(')'), "{build}");
    }

    #[test]
    fn every_log_line_is_indented() {
        let report = bug_report("first\nsecond");
        assert!(report.ends_with("\n    first\n    second\n"), "{report}");
        assert!(!report.contains("panicked at"));
    }
}
