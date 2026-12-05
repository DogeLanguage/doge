//! How typed, pasted, and piped input becomes entries to run. A line that
//! leaves a construct open asks for more; a construct entered over several lines
//! runs at a blank line once it is complete, so an `if` can still grow an `else`,
//! and a definition runs at the `wow` that closes it, which nothing can follow.
//! A blank line inside a construct that is still open (a function's body, say)
//! is kept, so pasted code keeps its blank lines. A block handed over at once
//! (a paste, or a recalled history entry) runs as soon as it is complete.

use doge_compiler::{parse_repl, ReplParse};

/// The keyword that ends a script; alone at the prompt it ends the session.
const END: &str = "wow";
const COMMAND_PREFIX: char = ':';

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Source to run as one snippet.
    Run(String),
    /// A `:` command line.
    Command(String),
    Exit,
}

#[derive(Default)]
pub(super) struct Input {
    buffer: String,
    lines: usize,
}

#[derive(PartialEq, Eq)]
enum Status {
    Complete,
    Incomplete,
    Error,
}

fn status(source: &str) -> Status {
    match parse_repl("<repl>", source) {
        ReplParse::Complete(_) => Status::Complete,
        ReplParse::Incomplete(_) => Status::Incomplete,
        ReplParse::Error(_) => Status::Error,
    }
}

/// A `wow` at the left edge. When what comes before it is complete it closes
/// nothing, so it is the `wow` that ends a script.
fn is_end(line: &str) -> bool {
    line.trim_end() == END
}

impl Input {
    /// Whether an unfinished entry is waiting for more lines.
    pub(super) fn pending(&self) -> bool {
        !self.buffer.is_empty()
    }

    /// The lines of the unfinished entry so far.
    pub(super) fn text(&self) -> &str {
        &self.buffer
    }

    pub(super) fn clear(&mut self) {
        self.buffer.clear();
        self.lines = 0;
    }

    /// One typed or piped line. A syntax error inside a construct of several
    /// lines is held until the construct ends (a blank line, or a `wow` at the
    /// left edge), so its remaining lines do not each report an error of their
    /// own, and its closing `wow` does not end the session.
    pub(super) fn line(&mut self, line: &str) -> Vec<Step> {
        let trimmed = line.trim();
        if !self.pending() {
            if trimmed.is_empty() {
                return Vec::new();
            }
            if trimmed == END {
                return vec![Step::Exit];
            }
            if trimmed.starts_with(COMMAND_PREFIX) {
                return vec![Step::Command(trimmed.to_string())];
            }
        } else {
            let before = status(&self.buffer);
            if before == Status::Complete && is_end(line) {
                return vec![Step::Run(self.take())];
            }
            if before == Status::Complete && line.starts_with(COMMAND_PREFIX) {
                return vec![Step::Run(self.take()), Step::Command(trimmed.to_string())];
            }
            if before == Status::Error {
                self.push(line);
                return if trimmed.is_empty() || is_end(line) {
                    vec![Step::Run(self.take())]
                } else {
                    Vec::new()
                };
            }
        }
        let opened = self.pending() && status(&self.buffer) == Status::Incomplete;
        self.push(line);
        let ready = match status(&self.buffer) {
            Status::Incomplete => false,
            // The `wow` that closes a definition leaves nothing it could grow.
            Status::Complete if opened && is_end(line) => true,
            Status::Error | Status::Complete => self.lines == 1 || trimmed.is_empty(),
        };
        if ready {
            vec![Step::Run(self.take())]
        } else {
            Vec::new()
        }
    }

    /// Several lines handed over at once: they run together, as one snippet,
    /// once complete. A script's closing `wow` ends the snippet before it.
    pub(super) fn block(&mut self, text: &str) -> Vec<Step> {
        if !text.contains('\n') {
            return self.line(text);
        }
        let mut steps = Vec::new();
        for line in text.lines() {
            if !self.pending() {
                if line.trim().is_empty() {
                    continue;
                }
                if line.trim() == END {
                    steps.push(Step::Exit);
                    return steps;
                }
            } else if is_end(line) && status(&self.buffer) == Status::Complete {
                steps.push(Step::Run(self.take()));
                continue;
            }
            self.push(line);
        }
        if self.pending() && status(&self.buffer) != Status::Incomplete {
            steps.push(Step::Run(self.take()));
        }
        steps
    }

    /// End of input: anything still pending runs (and reports what it lacks).
    pub(super) fn finish(&mut self) -> Option<String> {
        let pending = self.take();
        (!pending.trim().is_empty()).then_some(pending)
    }

    fn push(&mut self, line: &str) {
        self.buffer
            .push_str(line.strip_suffix('\r').unwrap_or(line));
        self.buffer.push('\n');
        self.lines += 1;
    }

    fn take(&mut self) -> String {
        self.lines = 0;
        std::mem::take(&mut self.buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(input: &str) -> Vec<Step> {
        let mut reader = Input::default();
        let mut steps = Vec::new();
        for line in input.lines() {
            for step in reader.line(line) {
                let exit = step == Step::Exit;
                steps.push(step);
                if exit {
                    return steps;
                }
            }
        }
        steps.extend(reader.finish().map(Step::Run));
        steps
    }

    fn run(source: &str) -> Step {
        Step::Run(source.to_string())
    }

    #[test]
    fn a_complete_line_runs_at_once() {
        assert_eq!(
            lines("bark 1\nbark 2\n"),
            [run("bark 1\n"), run("bark 2\n")]
        );
    }

    #[test]
    fn a_construct_runs_at_the_blank_line_after_it() {
        assert_eq!(
            lines("if true:\n    bark 1\nelse:\n    bark 2\n\nbark 3\n"),
            [
                run("if true:\n    bark 1\nelse:\n    bark 2\n\n"),
                run("bark 3\n")
            ]
        );
    }

    #[test]
    fn a_blank_line_inside_an_open_function_is_kept() {
        assert_eq!(
            lines("such f:\n    such x = 1\n\n    return x\nwow\n\nbark f()\n"),
            [
                run("such f:\n    such x = 1\n\n    return x\nwow\n"),
                run("bark f()\n")
            ]
        );
    }

    #[test]
    fn whatever_is_pending_at_the_end_of_input_runs() {
        assert_eq!(lines("such f:\n"), [run("such f:\n")]);
        assert_eq!(
            lines("if true:\n    bark 1\n"),
            [run("if true:\n    bark 1\n")]
        );
    }

    #[test]
    fn the_wow_that_closes_a_definition_runs_it_and_the_next_line_is_its_own() {
        assert_eq!(
            lines("such f:\n    return 1\nwow\nf()\n"),
            [run("such f:\n    return 1\nwow\n"), run("f()\n")]
        );
        assert_eq!(
            lines("many P:\n    so K = 1\nwow\nP.K\nwow\n"),
            [
                run("many P:\n    so K = 1\nwow\n"),
                run("P.K\n"),
                Step::Exit
            ]
        );
    }

    #[test]
    fn wow_alone_ends_the_session_and_wow_after_code_ends_that_code() {
        assert_eq!(
            lines("bark 1\nwow\nbark 2\n"),
            [run("bark 1\n"), Step::Exit]
        );
        assert_eq!(
            lines("if true:\n    bark 1\nwow\nbark 2\n"),
            [run("if true:\n    bark 1\n"), run("bark 2\n")]
        );
    }

    #[test]
    fn a_syntax_error_runs_at_once_to_be_reported() {
        assert_eq!(
            lines("bark )\nbark 1\n"),
            [run("bark )\n"), run("bark 1\n")]
        );
    }

    #[test]
    fn a_syntax_error_in_a_construct_is_reported_once_it_ends() {
        assert_eq!(
            lines("such f:\n    such = 1\n    return 2\nwow\nbark 3\n"),
            [
                run("such f:\n    such = 1\n    return 2\nwow\n"),
                run("bark 3\n")
            ]
        );
    }

    #[test]
    fn a_command_after_a_finished_construct_runs_it_first() {
        assert_eq!(
            lines("if true:\n    bark 1\n:help\n"),
            [run("if true:\n    bark 1\n"), Step::Command(":help".into())]
        );
    }

    #[test]
    fn a_colon_line_is_a_command() {
        assert_eq!(
            lines("  :load x.doge\n"),
            [Step::Command(":load x.doge".to_string())]
        );
    }

    #[test]
    fn a_pasted_script_runs_as_one_snippet_and_its_wow_ends_it() {
        let mut reader = Input::default();
        let script = "bark f()\n\nsuch f:\n    return 1\n\nwow\nwow\nbark 2\n";
        assert_eq!(
            reader.block(script),
            [
                run("bark f()\n\nsuch f:\n    return 1\n\nwow\n"),
                run("bark 2\n")
            ]
        );
        assert!(!reader.pending());
    }

    #[test]
    fn a_pasted_unfinished_construct_waits_for_more() {
        let mut reader = Input::default();
        assert_eq!(reader.block("such f:\n    return 1\n"), []);
        assert!(reader.pending());
        assert_eq!(reader.line("wow"), [run("such f:\n    return 1\nwow\n")]);
        assert!(!reader.pending());
    }
}
