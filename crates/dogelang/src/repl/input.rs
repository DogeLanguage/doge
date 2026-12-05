//! How typed, pasted, and piped input becomes entries to run. An entry runs as
//! soon as it is complete, unless it is a block statement (`if`, `for`, `while`,
//! `pls`) that a later clause could still extend: that runs at a blank line, or
//! at the next line at the left edge that is not an `elif`, `else`, `oh no`, or
//! `anyway` (which then starts an entry of its own). A function or class runs at
//! the `wow` that closes it, and a blank line inside it is kept, so pasted code
//! keeps its blank lines. A block handed over at once (a paste, or a recalled
//! history entry) runs as soon as it is complete.
//!
//! Each line is lexed once as it arrives ([`LineLexer`]); the entry is parsed
//! again only at a line that could finish it, so long input reads in linear time.

use doge_compiler::{parse_repl, Lead, LineLexer, LineStart, ReplParse};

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
    lexer: LineLexer,
    /// How the entry's first statement starts.
    lead: Option<Lead>,
    /// The entry is a block statement or a definition still open with no
    /// bracket or string open: it ends at a line that closes it.
    construct: bool,
    /// A parse of the entry found a syntax error: it runs, to report it, at the
    /// next blank line or `wow` at the left edge.
    broken: bool,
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
        self.take();
    }

    /// One typed or piped line.
    pub(super) fn line(&mut self, line: &str) -> Vec<Step> {
        if self.pending() {
            return self.more(line);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        if trimmed == END {
            return vec![Step::Exit];
        }
        if trimmed.starts_with(COMMAND_PREFIX) {
            return vec![Step::Command(trimmed.to_string())];
        }
        self.push(line);
        self.settle()
    }

    /// A line of an entry already under way.
    fn more(&mut self, line: &str) -> Vec<Step> {
        if !self.construct {
            self.push(line);
            return self.settle();
        }
        let start = self.lexer.push(line);
        let definition = self.lead == Some(Lead::Declaration);
        match start {
            LineStart::Continued | LineStart::Comment => self.append(line),
            LineStart::Statement { indent, .. } if indent > 0 => self.append(line),
            LineStart::Blank => {
                self.append(line);
                if !definition || self.broken {
                    return self.run_unless(Status::Incomplete);
                }
            }
            LineStart::Statement { lead, .. } if definition => {
                self.append(line);
                match status(&self.buffer) {
                    Status::Complete => return vec![Step::Run(self.take())],
                    Status::Error if lead == Lead::End => return vec![Step::Run(self.take())],
                    Status::Error => self.broken = true,
                    Status::Incomplete => {}
                }
            }
            LineStart::Statement {
                lead: Lead::Clause, ..
            } => self.append(line),
            LineStart::Statement {
                lead: Lead::End, ..
            } => {
                if status(&self.buffer) != Status::Complete {
                    self.append(line);
                }
                return vec![Step::Run(self.take())];
            }
            LineStart::Statement { .. } => {
                if status(&self.buffer) == Status::Incomplete {
                    self.append(line);
                    return self.run_unless(Status::Complete);
                }
                let mut steps = vec![Step::Run(self.take())];
                steps.extend(self.line(line));
                return steps;
            }
        }
        Vec::new()
    }

    /// After a line of an entry that is not a construct: runs the entry once
    /// it is complete (or broken) with nothing left open.
    fn settle(&mut self) -> Vec<Step> {
        if self.lexer.is_open() {
            return Vec::new();
        }
        match status(&self.buffer) {
            Status::Incomplete => {
                self.construct = true;
                Vec::new()
            }
            Status::Complete | Status::Error => vec![Step::Run(self.take())],
        }
    }

    /// Runs the entry unless it parses as `waiting`, or is still incomplete.
    fn run_unless(&mut self, waiting: Status) -> Vec<Step> {
        let now = status(&self.buffer);
        if now == waiting || now == Status::Incomplete {
            return Vec::new();
        }
        vec![Step::Run(self.take())]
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
            } else if is_end(line)
                && !self.lexer.is_open()
                && status(&self.buffer) == Status::Complete
            {
                steps.push(Step::Run(self.take()));
                continue;
            }
            self.push(line);
        }
        if self.pending() {
            match status(&self.buffer) {
                Status::Incomplete => self.construct = !self.lexer.is_open(),
                Status::Complete | Status::Error => steps.push(Step::Run(self.take())),
            }
        }
        steps
    }

    /// End of input: anything still pending runs (and reports what it lacks).
    pub(super) fn finish(&mut self) -> Option<String> {
        let pending = self.take();
        (!pending.trim().is_empty()).then_some(pending)
    }

    /// Lex `line` and add it to the entry.
    fn push(&mut self, line: &str) {
        if let LineStart::Statement { lead, .. } = self.lexer.push(line) {
            self.lead.get_or_insert(lead);
        }
        self.append(line);
    }

    /// Add an already lexed `line` to the entry.
    fn append(&mut self, line: &str) {
        self.buffer
            .push_str(line.strip_suffix('\r').unwrap_or(line));
        self.buffer.push('\n');
    }

    fn take(&mut self) -> String {
        self.lexer = LineLexer::default();
        self.lead = None;
        self.construct = false;
        self.broken = false;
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

    #[test]
    fn a_line_at_the_left_edge_after_a_block_runs_it_and_is_an_entry_of_its_own() {
        assert_eq!(
            lines("for i in range(2):\n    bark i\n1 + 1\n\"x\"\nsuch y = 3\ny\n"),
            [
                run("for i in range(2):\n    bark i\n"),
                run("1 + 1\n"),
                run("\"x\"\n"),
                run("such y = 3\n"),
                run("y\n")
            ]
        );
        assert_eq!(
            lines("if true:\n    bark 1 / 0\nbark \"after\"\n"),
            [run("if true:\n    bark 1 / 0\n"), run("bark \"after\"\n")]
        );
        assert_eq!(
            lines("pls\n    bark 1\noh no e!\n    bark 2\nanyway:\n    bark 3\nsuch f:\n    return 1\nwow\n"),
            [
                run("pls\n    bark 1\noh no e!\n    bark 2\nanyway:\n    bark 3\n"),
                run("such f:\n    return 1\nwow\n")
            ]
        );
    }

    #[test]
    fn a_bracket_or_long_string_runs_as_soon_as_it_closes() {
        assert_eq!(
            lines("[1,\n 2]\n\"s\"\n"),
            [run("[1,\n 2]\n"), run("\"s\"\n")]
        );
        assert_eq!(
            lines("such s = \"\"\"\nwow\n\nelse\n\"\"\"\nbark s\n"),
            [
                run("such s = \"\"\"\nwow\n\nelse\n\"\"\"\n"),
                run("bark s\n")
            ]
        );
        assert_eq!(
            lines("if [1,\n2]:\n    bark 1\n\nbark 2\n"),
            [run("if [1,\n2]:\n    bark 1\n\n"), run("bark 2\n")]
        );
    }

    #[test]
    fn a_block_whose_body_starts_at_the_left_edge_is_reported_at_once() {
        assert_eq!(
            lines("if true:\nbark 1\nbark 2\n"),
            [run("if true:\nbark 1\n"), run("bark 2\n")]
        );
    }
}
