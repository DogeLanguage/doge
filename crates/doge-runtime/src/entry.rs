//! How a Doge program starts, compiled or interpreted: the bug-report hook, the
//! script arguments, and a thread with a stack deep enough that the recursion
//! limit, never a native stack overflow, stops runaway recursion.

use std::ffi::OsString;
use std::io::Write as _;
use std::process::ExitCode;

use crate::bug::report_panics_as_bugs;
use crate::error::{os_problem, BIG_STACK_BYTES};
use crate::stdlib::env::set_script_args;

/// The exit code of a process that panicked: the hook has already printed the bug
/// report.
const EXIT_PANIC: u8 = 101;

/// The whole of a generated `main`: `files` are its sources (where a warning
/// points), and `program` builds the program's state, runs it, and reports its
/// result.
pub fn run_main(
    files: &'static [(&'static str, &'static [&'static str])],
    program: impl FnOnce() -> ExitCode + Send + 'static,
) -> ExitCode {
    crate::report::register_program_files(files);
    report_panics_as_bugs();
    set_script_args(script_args(std::env::args_os().skip(1)));
    on_big_stack(program).unwrap_or_else(|code| code)
}

/// The arguments `env.args()` reads, the same on both engines. An argument that is
/// not valid UTF-8 keeps its readable parts, each bad byte sequence becoming
/// U+FFFD.
pub fn script_args(args: impl IntoIterator<Item = OsString>) -> Vec<String> {
    args.into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

/// Runs `work` on a thread with a `BIG_STACK_BYTES` stack. The `Err` is the exit
/// code to end with, its message already printed.
pub fn on_big_stack<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ExitCode> {
    let worker = std::thread::Builder::new()
        .stack_size(BIG_STACK_BYTES)
        .spawn(work)
        .map_err(|err| {
            let _ = writeln!(
                std::io::stderr(),
                "very thread. much refuse.\n\n  \
                 doge could not start the thread that runs Doge code: {}\n\n\
                 such fix: free some memory or raise the process/thread limit (ulimit -u), then try again",
                os_problem(&err)
            );
            ExitCode::FAILURE
        })?;
    worker.join().map_err(|_| ExitCode::from(EXIT_PANIC))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn depth(n: u32) -> u32 {
        let frame = std::hint::black_box([0u8; 4096]);
        if n == 0 {
            return u32::from(frame[0]);
        }
        1 + depth(n - 1) + u32::from(frame[1])
    }

    #[test]
    fn the_big_stack_holds_what_the_default_one_cannot() {
        assert_eq!(on_big_stack(|| depth(10_000)), Ok(10_000));
    }

    #[cfg(unix)]
    #[test]
    fn a_non_utf8_argument_becomes_replacement_characters() {
        use std::os::unix::ffi::OsStringExt;
        let args = script_args([
            OsString::from("plain"),
            OsString::from_vec(vec![b'a', 0xff, b'b']),
        ]);
        assert_eq!(args, ["plain", "a\u{fffd}b"]);
    }
}
