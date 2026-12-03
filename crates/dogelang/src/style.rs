//! How `doge`'s own output looks: colour (the global `--color`, else
//! [`doge_runtime::use_color`]) and whether symbols such as `✓` print as
//! Unicode or ASCII.

use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use doge_runtime::{CLICOLOR_FORCE, NO_COLOR};

const RED: &str = "\x1b[1;31m";
const GREEN: &str = "\x1b[1;32m";
const YELLOW: &str = "\x1b[1;33m";
const CYAN: &str = "\x1b[36m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";
const FIX_PREFIX: &str = "such fix:";
const LOCALE_VARS: [&str; 3] = ["LC_ALL", "LC_CTYPE", "LANG"];

const AUTO: u8 = 0;
const ALWAYS: u8 = 1;
const NEVER: u8 = 2;

static CHOICE: AtomicU8 = AtomicU8::new(AUTO);
/// A report went to stderr since the last [`end_reports`].
static REPORTED: AtomicBool = AtomicBool::new(false);

/// Applies `--color auto|always|never`; any other value was refused by the parser.
pub fn set_color(choice: &str) {
    let choice = match choice {
        "always" => ALWAYS,
        "never" => NEVER,
        _ => AUTO,
    };
    CHOICE.store(choice, Ordering::Relaxed);
}

#[derive(Clone, Copy)]
pub enum Stream {
    Stdout,
    Stderr,
}

impl Stream {
    fn is_terminal(self) -> bool {
        match self {
            Stream::Stdout => std::io::stdout().is_terminal(),
            Stream::Stderr => std::io::stderr().is_terminal(),
        }
    }
}

/// Whether output to `stream` is coloured. `--color always` and `never` win over
/// the environment, as the NO_COLOR convention asks of a command-line flag.
pub fn color(stream: Stream) -> bool {
    match CHOICE.load(Ordering::Relaxed) {
        ALWAYS => true,
        NEVER => false,
        _ => doge_runtime::use_color(stream.is_terminal()),
    }
}

/// Hands `--color always|never` to a script's own process, whose uncaught-error
/// report follows [`doge_runtime::use_color`] alone.
pub fn pass_color(command: &mut std::process::Command) {
    match CHOICE.load(Ordering::Relaxed) {
        ALWAYS => {
            command.env_remove(NO_COLOR).env(CLICOLOR_FORCE, "1");
        }
        NEVER => {
            command.env(NO_COLOR, "1");
        }
        _ => {}
    }
}

/// An uncaught runtime error's report on stderr, coloured as `--color` decides.
pub fn eprint_uncaught(err: &doge_runtime::DogeError, sources: &doge_runtime::SourceTable) {
    eprint_block(&doge_runtime::uncaught_report(
        err,
        sources,
        color(Stream::Stderr),
    ));
}

/// Writes one report to stderr (a batch of diagnostics, a problem, a runtime
/// error), each line ended, after a blank line when another report came before
/// it: reports stand apart, as rustc's do.
pub fn eprint_block(text: &str) {
    if text.is_empty() {
        return;
    }
    let gap = if REPORTED.swap(true, Ordering::Relaxed) {
        "\n"
    } else {
        ""
    };
    eprint!("{gap}{text}");
}

/// Ends the reports so far with a blank line before `doge bark` runs the script:
/// a compiled script reports its error in its own process, which cannot know a
/// report came before, and the interpreter does the same to match it.
pub fn end_reports() {
    if REPORTED.swap(false, Ordering::Relaxed) {
        eprintln!();
    }
}

/// Starts afresh without a blank line, for the REPL's next entry: its prompt
/// already stands between the reports.
pub fn forget_reports() {
    REPORTED.store(false, Ordering::Relaxed);
}

/// Unicode symbols only on a terminal that shows them: a Windows console, or
/// elsewhere a locale (the first set of `LC_ALL`, `LC_CTYPE`, `LANG`) naming
/// UTF-8. Piped output and logs get ASCII.
pub fn unicode(stream: Stream) -> bool {
    stream.is_terminal() && (cfg!(windows) || utf8_locale(LOCALE_VARS.iter().map(std::env::var_os)))
}

fn utf8_locale(values: impl Iterator<Item = Option<std::ffi::OsString>>) -> bool {
    values
        .flatten()
        .find(|value| !value.is_empty())
        .and_then(|value| value.into_string().ok())
        .is_some_and(|locale| {
            let locale = locale.to_ascii_lowercase();
            locale.contains("utf-8") || locale.contains("utf8")
        })
}

/// Paints text for one stream, or leaves it plain.
#[derive(Clone, Copy)]
pub struct Painter {
    on: bool,
}

impl Painter {
    pub fn new(stream: Stream) -> Painter {
        Painter { on: color(stream) }
    }

    #[cfg(test)]
    pub fn new_plain() -> Painter {
        Painter { on: false }
    }

    fn paint(self, style: &str, text: &str) -> String {
        if self.on {
            format!("{style}{text}{RESET}")
        } else {
            text.to_string()
        }
    }

    pub fn red(self, text: &str) -> String {
        self.paint(RED, text)
    }

    pub fn green(self, text: &str) -> String {
        self.paint(GREEN, text)
    }

    pub fn yellow(self, text: &str) -> String {
        self.paint(YELLOW, text)
    }

    pub fn cyan(self, text: &str) -> String {
        self.paint(CYAN, text)
    }

    pub fn bold(self, text: &str) -> String {
        self.paint(BOLD, text)
    }
}

/// A report in the docs/ERRORS.md shape (headline, detail, `such fix:`) with the
/// headline and the fix label coloured as an error's are.
pub fn styled_report(text: &str, painter: Painter) -> String {
    styled(text, painter, Painter::red)
}

/// [`styled_report`] with `headline` painting the first line.
fn styled(text: &str, painter: Painter, headline: fn(Painter, &str) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let body = line.trim_end_matches('\n');
        let ending = &line[body.len()..];
        if index == 0 && !body.is_empty() {
            out.push_str(&headline(painter, body));
        } else if let Some(rest) = body.strip_prefix(FIX_PREFIX) {
            out.push_str(&painter.green(FIX_PREFIX));
            out.push_str(rest);
        } else {
            out.push_str(body);
        }
        out.push_str(ending);
    }
    out
}

/// Writes `text` to stdout. A reader that went away (`doge fmt - | head -1`)
/// ends doge quietly with 141, as a shell reports a program stopped by `SIGPIPE`;
/// any other write failure is ignored, as there is nowhere left to report it.
pub fn emit(text: &str) {
    let mut stdout = std::io::stdout().lock();
    let written = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush());
    if written.is_err_and(|err| err.kind() == std::io::ErrorKind::BrokenPipe) {
        std::process::exit(doge_runtime::BROKEN_PIPE_STATUS);
    }
}

/// Writes a report to stderr, coloured when stderr takes colour.
pub fn eprint_report(text: &str) {
    eprint_block(&format!(
        "{}\n",
        styled_report(text, Painter::new(Stream::Stderr))
    ));
}

/// Writes a warning to stderr: a report whose headline is coloured as a
/// warning diagnostic's is.
pub fn eprint_warning(text: &str) {
    let painter = Painter::new(Stream::Stderr);
    eprint_block(&format!("{}\n", styled(text, painter, Painter::yellow)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn locale(values: &[Option<&str>]) -> bool {
        utf8_locale(values.iter().map(|value| value.map(OsString::from)))
    }

    #[test]
    fn the_first_set_locale_variable_decides() {
        assert!(locale(&[None, None, Some("en_US.UTF-8")]));
        assert!(locale(&[Some("C.utf8"), None, None]));
        assert!(!locale(&[Some("C"), None, Some("en_US.UTF-8")]));
        assert!(locale(&[Some(""), None, Some("de_DE.UTF-8")]));
        assert!(!locale(&[None, None, None]));
        assert!(!locale(&[None, Some("POSIX"), None]));
    }

    #[test]
    fn a_report_colours_its_headline_and_fix_label() {
        let painter = Painter { on: true };
        let text = "very usage. much confuse.\n\n  detail\n\nsuch fix: do it";
        assert_eq!(
            styled_report(text, painter),
            format!("{RED}very usage. much confuse.{RESET}\n\n  detail\n\n{GREEN}such fix:{RESET} do it")
        );
        assert_eq!(styled_report(text, Painter { on: false }), text);
    }
}
