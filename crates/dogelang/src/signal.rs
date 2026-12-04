//! How `doge bark` ends when the compiled script it ran did not exit normally.

use std::process::ExitStatus;

/// The script's exit code; on Unix a script killed by a signal gives `128 + N`, as
/// a shell reports it. A crash signal is a Doge bug (generated code never runs
/// `unsafe`), reported as one; a stop signal from outside gets one plain line.
pub fn exit_code(status: ExitStatus) -> u8 {
    if let Some(code) = status.code() {
        return u8::try_from(code).unwrap_or(1);
    }
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        if let Some(message) = signal_report(signal) {
            crate::style::eprint_report(message.trim_end_matches('\n'));
        }
        return 128u8.saturating_add(signal.clamp(0, 127) as u8);
    }
    1
}

/// `None` when the shell would stay silent too: an interrupt or a closed pipe.
#[cfg(any(unix, test))]
fn signal_report(signal: i32) -> Option<String> {
    let name = signal_name(signal);
    match name {
        Some("SIGINT" | "SIGPIPE") => None,
        Some(
            crash @ ("SIGSEGV" | "SIGBUS" | "SIGILL" | "SIGFPE" | "SIGABRT" | "SIGTRAP" | "SIGSYS"),
        ) => Some(doge_runtime::bug_report(&format!(
            "the compiled script was killed by signal {signal} ({crash})"
        ))),
        Some(name) => Some(format!(
            "very stop. much signal.\n\n  your script was stopped by signal {signal} ({name}).\n"
        )),
        None => Some(format!(
            "very stop. much signal.\n\n  your script was stopped by signal {signal}.\n"
        )),
    }
}

/// The POSIX numbers every Unix shares, plus the two that differ on macOS.
#[cfg(any(unix, test))]
fn signal_name(signal: i32) -> Option<&'static str> {
    let bus = if cfg!(target_os = "macos") { 10 } else { 7 };
    let sys = if cfg!(target_os = "macos") { 12 } else { 31 };
    Some(match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        5 => "SIGTRAP",
        6 => "SIGABRT",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        n if n == bus => "SIGBUS",
        n if n == sys => "SIGSYS",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_signal_is_a_doge_bug() {
        let report = signal_report(11).expect("a segfault is reported");
        assert!(report.starts_with("very bug. much sorry."), "{report}");
        assert!(report.contains("signal 11 (SIGSEGV)"), "{report}");
    }

    #[test]
    fn a_stop_signal_is_one_plain_line_and_an_interrupt_is_silent() {
        assert_eq!(
            signal_report(15).as_deref(),
            Some("very stop. much signal.\n\n  your script was stopped by signal 15 (SIGTERM).\n")
        );
        assert_eq!(signal_report(2), None);
        assert_eq!(signal_report(13), None);
        assert!(signal_report(64).is_some_and(|line| line.contains("signal 64.")));
    }
}
