pub(super) use crate::ast::{BinOp, Expr, InterpPart, Param, Params, Script, Stmt, UnOp};
pub(super) use crate::diagnostics::{codes, Code, Diagnostic};
use crate::lexer;
pub(super) use crate::token::{Span, StrSegment, Token, TokenKind};

mod expr;
mod primary;
mod stmt;

pub(crate) use stmt::is_ident;
mod targets;
#[cfg(test)]
mod tests;

/// How deeply brackets, blocks, and operator chains such as `- - x` may nest. Past
/// it the parser reports a diagnostic instead of recursing further, so no input
/// can exhaust the stack of a thread with [`FRONT_END_STACK_BYTES`].
pub const MAX_NESTING: usize = 200;

/// The stack a thread running the front end (parse, check, format, codegen) on
/// untrusted source should have: ample for [`MAX_NESTING`] levels in every pass,
/// in a debug build too.
pub const FRONT_END_STACK_BYTES: usize = 64 * 1024 * 1024;

pub fn parse(path: &str, source: &str) -> Result<Script, Diagnostic> {
    let tokens = lexer::lex(path, source)?;
    let lines = crate::diagnostics::split_source_lines(source);
    Parser::new(path, &lines, tokens).parse_script()
}

pub enum ReplParse {
    Complete(Script),
    /// A half-typed block, definition, bracket, or string, carrying the
    /// diagnostic it would raise if forced. The REPL keeps reading lines.
    Incomplete(Diagnostic),
    /// A genuine syntax error, which the REPL reports and moves past.
    Error(Diagnostic),
}

/// Parse a REPL snippet. Unlike [`crate::parse`], the top level does not require
/// a closing `wow`, so a clean parse to end-of-input is [`ReplParse::Complete`]. A
/// parse that fails *at* end-of-input (cut off mid-construct) is
/// [`ReplParse::Incomplete`] so the caller can read another line; any failure
/// at a real token is [`ReplParse::Error`]. A leading top-level `wow` ends the
/// snippet, so the statements before it parse as complete.
pub fn parse_repl(path: &str, source: &str) -> ReplParse {
    let tokens = match lexer::lex(path, source) {
        Ok(tokens) => tokens,
        Err(diag) if diag.incomplete_input => return ReplParse::Incomplete(diag),
        Err(diag) => return ReplParse::Error(diag),
    };
    let lines = crate::diagnostics::split_source_lines(source);
    Parser::new(path, &lines, tokens).parse_repl_script()
}

struct Parser<'src> {
    path: &'src str,
    lines: &'src [String],
    tokens: Vec<Token>,
    pos: usize,
    /// The span of the last token consumed, where a construct being parsed ends.
    prev: Span,
    /// How many nested constructs enclose the cursor (see [`MAX_NESTING`]).
    depth: usize,
}

impl<'src> Parser<'src> {
    fn new(path: &'src str, lines: &'src [String], tokens: Vec<Token>) -> Parser<'src> {
        Parser {
            path,
            lines,
            tokens,
            pos: 0,
            prev: Span::default(),
            depth: 0,
        }
    }

    /// A fresh parser over `tokens`, borrowing this parser's path and source lines
    /// so diagnostics still render the right file and line, and inheriting its
    /// nesting depth. Used to parse the expression inside a `{…}` hole.
    fn sub(&self, tokens: Vec<Token>) -> Parser<'src> {
        Parser {
            depth: self.depth,
            ..Parser::new(self.path, self.lines, tokens)
        }
    }

    /// Run `parse` one nesting level deeper, or report the input as nested too
    /// deeply once it passes [`MAX_NESTING`].
    fn nested<T>(
        &mut self,
        parse: impl FnOnce(&mut Self) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
        if self.depth >= MAX_NESTING {
            return Err(self
                .diag(
                    codes::NESTED_TOO_DEEP,
                    self.current_span(),
                    format!("this nests more than {MAX_NESTING} levels deep"),
                )
                .with_hint(
                    "split it up: give an inner part its own name with such, or move it into a function",
                ));
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
    }

    /// The span from `start` to the end of the last token consumed.
    fn since(&self, start: Span) -> Span {
        start.to(self.prev)
    }

    fn peek(&self) -> &TokenKind {
        // The lexer always terminates the stream with Eof, so this is in range.
        &self.tokens[self.pos].kind
    }

    /// The token one past the cursor, used for the two-token `not in` operator.
    /// Past the end (Eof is the last token) this reports Eof.
    fn peek_next(&self) -> &TokenKind {
        let next = (self.pos + 1).min(self.tokens.len() - 1);
        &self.tokens[next].kind
    }

    fn current_span(&self) -> Span {
        self.tokens[self.pos].span
    }

    fn advance(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        self.prev = token.span;
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        token
    }

    fn is(&self, kind: &TokenKind) -> bool {
        self.peek() == kind
    }

    /// Consume a token of the given (payload-less) kind, or produce a
    /// "expected X but found Y" diagnostic.
    fn eat(&mut self, kind: TokenKind) -> Result<Token, Diagnostic> {
        if self.peek() == &kind {
            Ok(self.advance())
        } else {
            Err(self.unexpected(&kind.describe()))
        }
    }

    fn eat_ident(&mut self, what: &str) -> Result<(String, Span), Diagnostic> {
        let span = self.current_span();
        if let TokenKind::Ident(name) = self.peek() {
            let name = name.clone();
            self.advance();
            Ok((name, span))
        } else {
            Err(self.unexpected(what))
        }
    }

    /// "doge expected `what` here, but found …", at the cursor.
    fn unexpected(&self, what: &str) -> Diagnostic {
        self.diag(
            codes::UNEXPECTED_TOKEN,
            self.current_span(),
            format!(
                "doge expected {what} here, but found {}",
                self.peek().describe()
            ),
        )
    }

    fn diag(&self, code: Code, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::at(code, self.path, self.lines, span, message)
    }

    fn missing_wow(&self, what: &str) -> Diagnostic {
        self.diag(
            codes::MISSING_WOW,
            self.current_span(),
            format!("expected wow to close this {what}"),
        )
        .with_hint("every function, object, and script ends with wow (did the script end early?)")
    }

    fn parse_script(&mut self) -> Result<Script, Diagnostic> {
        let mut stmts = Vec::new();
        while !self.is(&TokenKind::Wow) {
            if self.is(&TokenKind::Eof) {
                return Err(self.missing_wow("script"));
            }
            stmts.push(self.parse_statement()?);
        }
        self.eat(TokenKind::Wow)?;
        // The lexer always follows the `wow` line with a Newline.
        if self.is(&TokenKind::Newline) {
            self.advance();
        }
        if !self.is(&TokenKind::Eof) {
            return Err(self
                .diag(
                    codes::AFTER_WOW,
                    self.current_span(),
                    "doge stops reading at wow, so nothing may come after it",
                )
                .with_hint("remove the lines after wow, or move them above it"));
        }
        Ok(Script { stmts })
    }

    /// Parse a REPL snippet's statements, stopping at end-of-input or a top-level
    /// `wow`. A statement that fails to parse ends the walk: a failure whose
    /// current token is `Eof` means the snippet was truncated ([`Incomplete`]),
    /// any other failure is a real [`Error`].
    ///
    /// [`Incomplete`]: ReplParse::Incomplete
    /// [`Error`]: ReplParse::Error
    fn parse_repl_script(&mut self) -> ReplParse {
        let mut stmts = Vec::new();
        while !self.is(&TokenKind::Eof) && !self.is(&TokenKind::Wow) {
            match self.parse_statement() {
                Ok(stmt) => stmts.push(stmt),
                Err(diag) => {
                    return if self.only_layout_left() {
                        ReplParse::Incomplete(diag.at_end_of_input())
                    } else {
                        ReplParse::Error(diag)
                    };
                }
            }
        }
        ReplParse::Complete(Script { stmts })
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

    fn python_habit(&self, message: &str, hint: &str) -> Diagnostic {
        self.diag(codes::PYTHON_HABIT, self.current_span(), message)
            .with_hint(hint)
    }
}
