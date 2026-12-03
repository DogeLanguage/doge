pub(super) use crate::diagnostics::{codes, Code, Diagnostic};
use crate::keywords;
pub(super) use crate::token::{Span, StrSegment, Token, TokenKind};

mod scan;
mod strings;
#[cfg(test)]
mod tests;

pub fn lex(path: &str, source: &str) -> Result<Vec<Token>, Diagnostic> {
    Lexer::new(path, source).run().map(|(tokens, _)| tokens)
}

/// Lex like [`lex`], but also return the `#` comments the lexer skipped. Only the
/// formatter needs these; the rest of the pipeline discards them via [`lex`].
pub(crate) fn lex_with_comments(
    path: &str,
    source: &str,
) -> Result<(Vec<Token>, Vec<Comment>), Diagnostic> {
    Lexer::new(path, source).run()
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
    /// For the line being lexed: the byte offset of each character within the
    /// line, plus one past the last, so a character range maps to bytes.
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
    /// True while lexing the inside of a `{…}` interpolation hole, where a `#` is
    /// not a comment (holes never contain comments) and must not be recorded.
    in_hole: bool,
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
            in_hole: false,
        }
    }

    fn run(mut self) -> Result<(Vec<Token>, Vec<Comment>), Diagnostic> {
        // Clone the line list up front so the borrow checker lets us read a line
        // while pushing tokens; lines never change during lexing.
        let lines = self.lines.clone();
        for (idx, text) in lines.iter().enumerate() {
            let ln = (idx + 1) as u32;
            let chars: Vec<char> = text.chars().collect();
            self.char_bytes.clear();
            let mut at = self.line_starts[idx];
            for c in &chars {
                self.char_bytes.push(at);
                at += c.len_utf8();
            }
            self.char_bytes.push(at);

            let start = if self.bracket_stack.is_empty() {
                match self.begin_logical_line(&chars, ln)? {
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

            self.lex_line(&chars, ln, start)?;

            // A logical line ends only when no bracket is open (implicit joining).
            if self.bracket_stack.is_empty() {
                let end = self.span(ln, chars.len(), chars.len());
                self.push(TokenKind::Newline, end);
            }
        }

        if let Some(open) = self.bracket_stack.first() {
            return Err(self.unclosed_bracket(*open).at_end_of_input());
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
        Ok((self.tokens, self.comments))
    }

    /// Handle the indentation of a fresh logical line (bracket depth 0). Returns
    /// `Ok(None)` for blank/comment lines (which emit nothing) or `Ok(Some(i))`
    /// with the index of the first content character.
    fn begin_logical_line(&mut self, chars: &[char], ln: u32) -> Result<Option<usize>, Diagnostic> {
        let mut i = 0;
        let mut tab_at: Option<usize> = None;
        while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
            if chars[i] == '\t' && tab_at.is_none() {
                tab_at = Some(i);
            }
            i += 1;
        }

        // Blank or comment-only lines never affect indentation, so a tab on one is
        // harmless.
        if i >= chars.len() {
            return Ok(None);
        }
        if chars[i] == '#' {
            self.record_comment(ln, i, chars);
            return Ok(None);
        }

        if let Some(tab) = tab_at {
            return Err(self
                .diag(
                    codes::TAB_INDENT,
                    self.span(ln, tab, tab + 1),
                    "tabs cannot be used to indent",
                )
                .with_hint("indent with spaces"));
        }

        let count = i; // all leading whitespace is spaces here
        let top = *self
            .indent_stack
            .last()
            .expect("compiler bug: indent stack keeps its base 0");
        let indent = self.span(ln, 0, count);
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
                return Err(self
                    .diag(
                        codes::INDENT_MISMATCH,
                        indent,
                        "this line does not line up with any block",
                    )
                    .with_hint("match the indentation of an outer block"));
            }
        }
        Ok(Some(i))
    }

    /// Lex the content of one physical line, from `start` to its end, appending
    /// tokens. Stops at a `#` comment. Bracket depth may change as a side effect.
    fn lex_line(&mut self, chars: &[char], ln: u32, start: usize) -> Result<(), Diagnostic> {
        self.lex_range(chars, ln, start, chars.len())
    }

    /// Lex the half-open character range `[start, end)` of one physical line,
    /// appending tokens. Stops at a `#` comment. Used both for a whole line
    /// (`end == chars.len()`) and for the content of a `{…}` interpolation hole.
    fn lex_range(
        &mut self,
        chars: &[char],
        ln: u32,
        start: usize,
        end: usize,
    ) -> Result<(), Diagnostic> {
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
                i = self.lex_number(chars, ln, i)?;
                continue;
            }
            if c == '"' {
                i = self.lex_string(chars, ln, i)?;
                continue;
            }

            i = self.lex_operator(chars, ln, i)?;
        }
        Ok(())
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
