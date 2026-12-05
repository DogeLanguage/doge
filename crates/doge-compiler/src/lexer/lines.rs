//! Lexing input a line at a time as it arrives, so a REPL learns what each
//! line starts without lexing everything before it again.

use super::*;

/// A lexer fed one line at a time, keeping the brackets and `"""` strings the
/// lines so far left open.
pub struct LineLexer {
    lexer: Lexer,
    /// Bytes fed so far, newlines included: where the next line starts.
    fed: usize,
}

/// What a line fed to a [`LineLexer`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStart {
    /// More of a bracket or a `"""` string an earlier line opened.
    Continued,
    /// Nothing but whitespace.
    Blank,
    /// Only a `#` comment.
    Comment,
    /// The first line of a statement, `indent` columns in.
    Statement { indent: usize, lead: Lead },
}

/// The first word of a statement's first line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lead {
    /// `elif`, `else`, `oh no`, or `anyway`: a clause that carries on the block
    /// statement before it.
    Clause,
    /// `wow`.
    End,
    /// `such` or `many`: a variable, function, or class.
    Declaration,
    Other,
}

impl Default for LineLexer {
    fn default() -> Self {
        let mut lexer = Lexer::new("", "");
        lexer.lines.clear();
        lexer.line_starts.clear();
        LineLexer { lexer, fed: 0 }
    }
}

impl LineLexer {
    /// Lex one more line, `\n` not included.
    pub fn push(&mut self, line: &str) -> LineStart {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let continued = self.is_open();
        let tokens = self.lexer.tokens.len();
        let idx = self.lexer.lines.len();
        self.lexer.lines.push(line.to_string());
        self.lexer.line_starts.push(self.fed);
        self.fed += line.len() + 1;
        self.lexer.lex_physical_line(idx);
        if continued {
            return LineStart::Continued;
        }
        let first = self
            .lexer
            .tokens
            .iter()
            .skip(tokens)
            .find(|token| !matches!(token.kind, TokenKind::Indent | TokenKind::Dedent));
        let Some(first) = first else {
            return if line.trim().is_empty() {
                LineStart::Blank
            } else {
                LineStart::Comment
            };
        };
        let lead = match first.kind {
            TokenKind::Elif | TokenKind::Else | TokenKind::OhNo | TokenKind::Anyway => Lead::Clause,
            TokenKind::Wow => Lead::End,
            TokenKind::Such | TokenKind::Many => Lead::Declaration,
            _ => Lead::Other,
        };
        LineStart::Statement {
            indent: first.span.col.saturating_sub(1) as usize,
            lead,
        }
    }

    /// Whether a bracket or a `"""` string is still open after the lines so far.
    pub fn is_open(&self) -> bool {
        !self.lexer.bracket_stack.is_empty() || self.lexer.multiline.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts(source: &str) -> Vec<LineStart> {
        let mut lexer = LineLexer::default();
        source.lines().map(|line| lexer.push(line)).collect()
    }

    fn statement(indent: usize, lead: Lead) -> LineStart {
        LineStart::Statement { indent, lead }
    }

    #[test]
    fn each_line_says_what_it_starts() {
        assert_eq!(
            starts("if x:\n    bark 1\n\n  # note\nelse:\noh no e!\nwow\nsuch f:\nmany A:\n"),
            [
                statement(0, Lead::Other),
                statement(4, Lead::Other),
                LineStart::Blank,
                LineStart::Comment,
                statement(0, Lead::Clause),
                statement(0, Lead::Clause),
                statement(0, Lead::End),
                statement(0, Lead::Declaration),
                statement(0, Lead::Declaration),
            ]
        );
    }

    #[test]
    fn brackets_and_long_strings_carry_on_across_lines() {
        let mut lexer = LineLexer::default();
        assert_eq!(lexer.push("such xs = [1,"), statement(0, Lead::Declaration));
        assert!(lexer.is_open());
        assert_eq!(lexer.push("else"), LineStart::Continued);
        assert_eq!(lexer.push("]"), LineStart::Continued);
        assert!(!lexer.is_open());
        assert_eq!(
            lexer.push("such s = \"\"\""),
            statement(0, Lead::Declaration)
        );
        assert_eq!(lexer.push("wow"), LineStart::Continued);
        assert!(lexer.is_open());
        assert_eq!(lexer.push("\"\"\""), LineStart::Continued);
        assert!(!lexer.is_open());
        assert_eq!(lexer.push("bark \"a # b\" # c"), statement(0, Lead::Other));
    }
}
