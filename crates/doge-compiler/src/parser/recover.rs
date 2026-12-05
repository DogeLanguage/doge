//! Error recovery: a statement that fails to parse is reported and skipped (its
//! line, any block its header opened, and any `elif`/`else`/`oh no` clause
//! hanging off it), and parsing resumes at the next statement, so one run finds
//! every syntax error without repeating one as several.

use super::*;

impl Parser<'_> {
    /// Parse one statement into `stmts`, or report why it failed and skip past
    /// it. `top_level` is true outside every block.
    pub(super) fn statement_into(&mut self, stmts: &mut Vec<Stmt>, top_level: bool) {
        let start = self.pos;
        match self.parse_statement() {
            Ok(stmt) => stmts.push(stmt),
            Err(diag) => {
                let diag = if self.only_layout_left() {
                    diag.at_end_of_input()
                } else {
                    diag
                };
                self.report(diag);
                let definition = self.starts_definition(start);
                self.recover(start);
                while matches!(
                    self.peek(),
                    TokenKind::Elif | TokenKind::Else | TokenKind::OhNo | TokenKind::Anyway
                ) {
                    let clause = self.pos;
                    self.recover(clause);
                }
                if definition {
                    self.skip_closing_wow(top_level);
                }
            }
        }
    }

    /// Whether nothing but line ends and indentation changes remain: a failure
    /// here means the input stopped short, such as a block header with no body yet.
    fn only_layout_left(&self) -> bool {
        self.tokens[self.pos..].iter().all(|token| {
            matches!(
                token.kind,
                TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent | TokenKind::Eof
            )
        })
    }

    /// Record a statement's error, unless it only repeats one already known: a
    /// lexical error in the logical line it is on, the end of input inside a
    /// bracket, or another error at the same spot.
    pub(super) fn report(&mut self, diag: Diagnostic) {
        let at_end = self.tokens.last().is_some_and(|eof| diag.span == eof.span);
        if at_end && self.cut_off {
            return;
        }
        let lines = self.logical_line_start(diag.span)..=diag.span.line;
        if self.poisoned_lines.iter().any(|line| lines.contains(line)) {
            return;
        }
        if self
            .errors
            .iter()
            .any(|seen| seen.span.start == diag.span.start)
        {
            return;
        }
        self.errors
            .push(if at_end { diag.at_end_of_input() } else { diag });
    }

    /// The physical line where the logical line holding `span` begins: a line
    /// joined across brackets starts on the line of its first token.
    fn logical_line_start(&self, span: Span) -> u32 {
        let at = self
            .tokens
            .partition_point(|token| token.span.start < span.start);
        let first = self.tokens[..at]
            .iter()
            .rposition(|token| {
                matches!(
                    token.kind,
                    TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                )
            })
            .map_or(0, |boundary| boundary + 1);
        self.tokens
            .get(first)
            .map_or(span.line, |token| token.span.line)
            .min(span.line)
    }

    /// Skip the rest of a failed statement that began at token `start`: up to its
    /// line end, then through any block that line opens. Stops early at a line
    /// boundary when the failure was already there, or at the end of the block
    /// enclosing the statement.
    fn recover(&mut self, start: usize) {
        let mut open: usize = self.tokens[start..self.pos]
            .iter()
            .map(|token| match token.kind {
                TokenKind::Indent => 1,
                TokenKind::Dedent => -1,
                _ => 0,
            })
            .sum::<isize>()
            .max(0) as usize;
        if self.pos == start {
            match self.peek() {
                TokenKind::Eof => return,
                TokenKind::Dedent => {
                    self.advance();
                    return;
                }
                _ => {}
            }
        } else if open == 0
            && matches!(
                self.tokens[self.pos - 1].kind,
                TokenKind::Newline | TokenKind::Dedent
            )
        {
            return;
        }
        loop {
            match self.peek() {
                TokenKind::Eof => return,
                TokenKind::Indent => open += 1,
                TokenKind::Dedent if open == 0 => return,
                TokenKind::Dedent => {
                    open -= 1;
                    if open == 0 {
                        self.advance();
                        return;
                    }
                }
                TokenKind::Newline if open == 0 => {
                    self.advance();
                    if !self.is(&TokenKind::Indent) {
                        return;
                    }
                    continue;
                }
                _ => {}
            }
            self.advance();
        }
    }

    /// Whether the statement at token `start` defines a function or object, whose
    /// `wow` line outlives a failed header.
    fn starts_definition(&self, start: usize) -> bool {
        let kind = |k: usize| self.tokens.get(start + k).map(|t| &t.kind);
        match kind(0) {
            Some(TokenKind::Such) => !matches!(kind(2), Some(TokenKind::Eq | TokenKind::Comma)),
            Some(TokenKind::Many | TokenKind::Def | TokenKind::Class) => true,
            Some(TokenKind::Ident(word)) => foreign::FUNCTION_WORDS.contains(&word.as_str()),
            _ => false,
        }
    }

    /// After a failed definition, its `wow` line. At the top level a `wow` with
    /// nothing after it is the script's own, so it stays.
    fn skip_closing_wow(&mut self, top_level: bool) {
        if !self.is(&TokenKind::Wow) {
            return;
        }
        let after = self.pos + 1 + usize::from(self.peek_next() == &TokenKind::Newline);
        let script_end = self
            .tokens
            .get(after)
            .is_none_or(|token| token.kind == TokenKind::Eof);
        if top_level && script_end {
            return;
        }
        self.advance();
        if self.is(&TokenKind::Newline) {
            self.advance();
        }
    }
}
