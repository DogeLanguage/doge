pub(super) use crate::diagnostics::{codes, Code, Diagnostic};
use crate::keywords;
pub(super) use crate::token::{Span, StrSegment, Token, TokenKind};

mod scan;
mod spec;
mod strings;
#[cfg(test)]
mod tests;

/// A Tab advances an indentation to the next multiple of this, as in Python's
/// tokenizer, so the rest of a tab-indented file still lexes after its error.
const TAB_STOP: usize = 8;

/// The token stream of a whole source, with every lexical error found on the way.
/// Each error recovers in place (a bad literal still yields a token), so the
/// stream always parses on to the end.
pub(crate) struct Lexed {
    pub(crate) tokens: Vec<Token>,
    /// The `#` comments skipped, kept only for the formatter.
    pub(crate) comments: Vec<Comment>,
    pub(crate) diags: Vec<Diagnostic>,
    /// Lines whose tokens an error left unreliable (a skipped character, a string
    /// cut at the line end): a parse error in a statement touching one would
    /// only repeat it, so the parser drops it.
    pub(crate) poisoned_lines: Vec<u32>,
}

pub(crate) fn lex(path: &str, source: &str) -> Lexed {
    Lexer::new(path, source).run()
}

/// The lines a runtime error report shows, split as
/// [`crate::split_source_lines`] splits them, each without its `#` comment and
/// the blanks before it: a built binary embeds these, so it carries no comment.
pub fn report_lines(source: &str) -> Vec<String> {
    let mut lines = crate::diagnostics::split_source_lines(source);
    for comment in lex("", source).comments {
        let at = (comment.line as usize).checked_sub(1);
        if let Some(line) = at.and_then(|at| lines.get_mut(at)) {
            let code: String = line.chars().take(comment.col as usize - 1).collect();
            *line = code.trim_end().to_string();
        }
    }
    lines
}

/// A `#` comment the lexer skipped over, kept only for the formatter (comments
/// carry no meaning to the parser, checks, or codegen).
#[derive(Debug, Clone)]
pub(crate) struct Comment {
    /// 1-based source line the `#` sits on.
    pub(crate) line: u32,
    /// 1-based column of the `#`.
    pub(crate) col: u32,
    /// The text after the `#`, trailing whitespace trimmed, `#` excluded.
    pub(crate) text: String,
}

struct Lexer {
    path: String,
    /// Physical lines, `\r` stripped, indexed 0-based (line N is `lines[N-1]`).
    lines: Vec<String>,
    /// Byte offset in the source where each physical line starts.
    line_starts: Vec<usize>,
    /// For the line being lexed: the source byte offset of each character, plus
    /// one past the last, so a character range maps to a byte range.
    char_bytes: Vec<usize>,
    /// The empty span at the end of the source, where the end-of-input tokens sit.
    end: Span,
    /// Indentation widths of currently open blocks; always starts with `0`.
    indent_stack: Vec<usize>,
    /// Spans of the currently open `(` `[` `{`; its length is the bracket depth.
    /// Tracking spans (not just a count) lets EOF point at the unclosed opener.
    bracket_stack: Vec<Span>,
    tokens: Vec<Token>,
    comments: Vec<Comment>,
    diags: Vec<Diagnostic>,
    poisoned_lines: Vec<u32>,
    /// The first tab-indentation error and how many lines indent with a tab: one
    /// error names them all.
    first_tab: Option<usize>,
    tab_lines: usize,
    /// How many `{…}` holes enclose the cursor (see [`crate::parser::MAX_NESTING`]).
    hole_depth: usize,
    /// True while lexing the inside of a `{…}` interpolation hole, where a `#` is
    /// not a comment (holes never contain comments) and must not be recorded.
    in_hole: bool,
    /// The `"""` string whose closing line has not been reached yet.
    multiline: Option<strings::OpenMultiline>,
}

impl Lexer {
    fn new(path: &str, source: &str) -> Lexer {
        let lines = crate::diagnostics::split_source_lines(source);
        let line_starts = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        Lexer {
            path: path.to_string(),
            lines,
            line_starts,
            char_bytes: Vec::new(),
            end: Span::end_of(source),
            indent_stack: vec![0],
            bracket_stack: Vec::new(),
            tokens: Vec::new(),
            comments: Vec::new(),
            diags: Vec::new(),
            poisoned_lines: Vec::new(),
            first_tab: None,
            tab_lines: 0,
            hole_depth: 0,
            in_hole: false,
            multiline: None,
        }
    }

    fn run(mut self) -> Lexed {
        for idx in 0..self.lines.len() {
            let ln = (idx + 1) as u32;
            let chars = self.load_line(idx);

            let start = if let Some(open) = self.multiline.take() {
                match closing_quotes(&chars) {
                    Some(close) => self.close_multiline(open, ln, close),
                    None => {
                        self.multiline = Some(open);
                        continue;
                    }
                }
            } else if self.bracket_stack.is_empty() {
                match self.begin_logical_line(&chars, ln) {
                    None => continue,
                    Some(start) => start,
                }
            } else {
                // Inside brackets: skip leading whitespace, no indentation work.
                let mut i = 0;
                while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                    i += 1;
                }
                if i >= chars.len() {
                    continue;
                }
                if chars[i] == '#' {
                    self.record_comment(ln, i, &chars);
                    continue;
                }
                i
            };

            self.lex_line(&chars, ln, start);

            // A logical line ends only when no bracket or multiline string is
            // open (implicit joining).
            if self.bracket_stack.is_empty() && self.multiline.is_none() {
                let end = self.span(ln, chars.len(), chars.len());
                self.push(TokenKind::Newline, end);
            }
        }

        if let Some(open) = self.multiline.take() {
            self.unclosed_multiline(open);
            if self.bracket_stack.is_empty() {
                let end = self.end;
                self.push(TokenKind::Newline, end);
            }
        }
        if let Some(&open) = self.bracket_stack.first() {
            let diag = self.unclosed_bracket(open).at_end_of_input();
            self.report(diag, true);
            self.bracket_stack.clear();
            let end = self.end;
            self.push(TokenKind::Newline, end);
        }
        if let (Some(first), true) = (self.first_tab, self.tab_lines > 1) {
            self.diags[first].message = format!(
                "tabs cannot be used to indent, and {} lines here start with one",
                self.tab_lines
            );
        }
        let end = self.end;
        while *self
            .indent_stack
            .last()
            .expect("compiler bug: indent stack keeps its base 0")
            > 0
        {
            self.indent_stack.pop();
            self.push(TokenKind::Dedent, end);
        }
        self.push(TokenKind::Eof, end);
        Lexed {
            tokens: self.tokens,
            comments: self.comments,
            diags: self.diags,
            poisoned_lines: self.poisoned_lines,
        }
    }

    /// The characters of line `idx` (0-based), made the line being lexed: spans
    /// map its character ranges to bytes from here on.
    fn load_line(&mut self, idx: usize) -> Vec<char> {
        let chars: Vec<char> = self.lines[idx].chars().collect();
        self.char_bytes.clear();
        let mut at = self.line_starts[idx];
        for c in &chars {
            self.char_bytes.push(at);
            at += c.len_utf8();
        }
        self.char_bytes.push(at);
        chars
    }

    /// Handle the indentation of a fresh logical line (bracket depth 0). Returns
    /// `None` for blank/comment lines (which emit nothing) or `Some(i)` with the
    /// index of the first content character.
    fn begin_logical_line(&mut self, chars: &[char], ln: u32) -> Option<usize> {
        let mut i = 0;
        let mut count = 0;
        let mut tab_at: Option<usize> = None;
        while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
            if chars[i] == '\t' {
                tab_at.get_or_insert(i);
                count = (count / TAB_STOP + 1) * TAB_STOP;
            } else {
                count += 1;
            }
            i += 1;
        }

        // Blank or comment-only lines never affect indentation, so a tab on one is
        // harmless.
        if i >= chars.len() {
            return None;
        }
        if chars[i] == '#' {
            self.record_comment(ln, i, chars);
            return None;
        }

        if let Some(tab) = tab_at {
            self.tab_lines += 1;
            if self.first_tab.is_none() {
                self.first_tab = Some(self.diags.len());
                let diag = self
                    .diag(
                        codes::TAB_INDENT,
                        self.span(ln, tab, tab + 1),
                        "tabs cannot be used to indent",
                    )
                    .with_hint("indent with spaces");
                self.report(diag, false);
            }
        }

        let top = *self
            .indent_stack
            .last()
            .expect("compiler bug: indent stack keeps its base 0");
        let indent = self.span(ln, 0, i);
        if count > top {
            self.indent_stack.push(count);
            self.push(TokenKind::Indent, indent);
        } else if count < top {
            while *self
                .indent_stack
                .last()
                .expect("compiler bug: indent stack keeps its base 0")
                > count
            {
                self.indent_stack.pop();
                self.push(TokenKind::Dedent, indent);
            }
            if *self
                .indent_stack
                .last()
                .expect("compiler bug: indent stack keeps its base 0")
                != count
            {
                let diag = self
                    .diag(
                        codes::INDENT_MISMATCH,
                        indent,
                        "this line does not line up with any block",
                    )
                    .with_hint("match the indentation of an outer block");
                self.report(diag, true);
            }
        }
        Some(i)
    }

    /// Lex the content of one physical line, from `start` to its end, appending
    /// tokens. Stops at a `#` comment. Bracket depth may change as a side effect.
    fn lex_line(&mut self, chars: &[char], ln: u32, start: usize) {
        self.lex_range(chars, ln, start, chars.len());
    }

    /// Lex the half-open character range `[start, end)` of one physical line,
    /// appending tokens. Stops at a `#` comment. Used both for a whole line
    /// (`end == chars.len()`) and for the content of a `{…}` interpolation hole.
    fn lex_range(&mut self, chars: &[char], ln: u32, start: usize, end: usize) {
        let mut i = start;
        while i < end {
            let c = chars[i];

            if c == ' ' || c == '\t' {
                i += 1;
                continue;
            }
            if c == '#' {
                // A `#` inside a `{…}` hole is not a comment; only top-level
                // line scanning records comments.
                if !self.in_hole {
                    self.record_comment(ln, i, chars);
                }
                break; // comment runs to end of line
            }

            if c.is_ascii_alphabetic() || c == '_' {
                i = self.lex_word(chars, ln, i);
                continue;
            }
            if c.is_ascii_digit() {
                i = self.lex_number(chars, ln, i);
                continue;
            }
            if c == '"' {
                i = self.lex_string(chars, ln, i);
                continue;
            }

            i = self.lex_operator(chars, ln, i, end);
        }
    }

    /// Record a lexical error. A `poisons` error leaves the tokens around it
    /// unreliable, so the parser drops its own errors on that line.
    fn report(&mut self, diag: Diagnostic, poisons: bool) {
        if poisons {
            self.poisoned_lines
                .extend(diag.span.line..=diag.span.end_line.max(diag.span.line));
        }
        self.diags.push(diag);
    }

    fn push(&mut self, kind: TokenKind, span: Span) {
        self.tokens.push(Token { kind, span });
    }

    /// The span of characters `[from, to)` of line `ln`, the line being lexed.
    fn span(&self, ln: u32, from: usize, to: usize) -> Span {
        let start = self.char_bytes[from];
        Span::on_line(ln, from + 1, start, to - from, self.char_bytes[to] - start)
    }

    fn unclosed_bracket(&self, open: Span) -> Diagnostic {
        self.diag(
            codes::UNCLOSED_BRACKET,
            open,
            "this bracket was never closed",
        )
        .with_hint("add the matching closing bracket")
    }

    /// Record a `#` comment starting at `hash_index` (its text runs to the end of
    /// the physical line). The text keeps its leading space but is trimmed of any
    /// trailing whitespace, so the formatter can re-emit it verbatim.
    fn record_comment(&mut self, ln: u32, hash_index: usize, chars: &[char]) {
        let text: String = chars[hash_index + 1..].iter().collect();
        self.comments.push(Comment {
            line: ln,
            col: (hash_index + 1) as u32,
            text: text.trim_end().to_string(),
        });
    }

    fn diag(&self, code: Code, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::at(code, &self.path, &self.lines, span, message)
    }
}

/// Where a line that closes a multiline string has its `"""`: first, after
/// nothing but indentation.
fn closing_quotes(chars: &[char]) -> Option<usize> {
    let at = chars.iter().position(|&c| c != ' ' && c != '\t')?;
    chars[at..].starts_with(&['"'; 3]).then_some(at)
}
