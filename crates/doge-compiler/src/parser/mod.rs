pub(super) use crate::ast::{
    Alias, BinOp, Catch, Expr, InterpPart, Param, Params, Parent, Res, Script, Stmt, UnOp,
};
pub(super) use crate::diagnostics::{codes, Code, Diagnostic, Diagnostics};
use crate::lexer;
pub(super) use crate::token::{Span, StrSegment, Token, TokenKind};

mod compound;
mod expr;
mod foreign;
mod imports;
mod primary;
mod recover;
mod scoped;
mod stmt;

pub(crate) use imports::is_ident;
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

/// The diagnostic for a construct at `span` nested past [`MAX_NESTING`].
pub(crate) fn too_deep(path: &str, lines: &[String], span: Span) -> Diagnostic {
    Diagnostic::at(
        codes::NESTED_TOO_DEEP,
        path,
        lines,
        span,
        format!("this nests more than {MAX_NESTING} levels deep"),
    )
    .with_hint("split it up: give an inner part its own name with such, or move it into a function")
}

/// Lex and parse a whole script, recovering after each error so one run finds
/// every syntax error. `Err` holds them all, in source order.
pub fn parse(path: &str, source: &str) -> Result<Script, Diagnostics> {
    match parse_recovering(path, source) {
        (script, diags) if diags.is_empty() => Ok(script),
        (_, diags) => Err(diags),
    }
}

/// Parse like [`parse`], returning every statement that did parse alongside the
/// errors, so the loader can still follow a broken file's imports.
pub(crate) fn parse_recovering(path: &str, source: &str) -> (Script, Diagnostics) {
    let lexed = lexer::lex(path, source);
    let lines = crate::diagnostics::split_source_lines(source);
    let mut parser = Parser::new(path, &lines, lexed.tokens);
    parser.poisoned_lines = lexed.poisoned_lines;
    parser.cut_off = lexed.diags.iter().any(|d| d.incomplete_input);
    let script = parser.parse_script();
    (script, in_order(lexed.diags, parser.errors))
}

/// The lexer's and the parser's errors together, in source order.
fn in_order(lexed: Vec<Diagnostic>, parsed: Vec<Diagnostic>) -> Diagnostics {
    let mut diags = Diagnostics::from(lexed);
    diags.extend(parsed);
    diags.sort(|_| 0);
    diags
}

pub enum ReplParse {
    Complete(Script),
    /// A half-typed block, definition, bracket, or string, carrying the
    /// diagnostic it would raise if forced. The REPL keeps reading lines.
    Incomplete(Diagnostic),
    /// Genuine syntax errors, which the REPL reports and moves past.
    Error(Diagnostics),
}

/// Parse a REPL snippet. Unlike [`crate::parse`], the top level does not require
/// a closing `wow`, so a clean parse to end-of-input is [`ReplParse::Complete`].
/// When the first problem is that the input stops mid-construct (an open block,
/// bracket, or string), the snippet is [`ReplParse::Incomplete`] so the caller
/// can read another line; otherwise every error is a [`ReplParse::Error`]. A
/// leading top-level `wow` ends the snippet, so the statements before it parse
/// as complete.
pub fn parse_repl(path: &str, source: &str) -> ReplParse {
    let lexed = lexer::lex(path, source);
    let lines = crate::diagnostics::split_source_lines(source);
    let mut parser = Parser::new(path, &lines, lexed.tokens);
    parser.poisoned_lines = lexed.poisoned_lines;
    parser.cut_off = lexed.diags.iter().any(|d| d.incomplete_input);
    let script = parser.parse_repl_script();
    let diags = in_order(lexed.diags, parser.errors);
    match diags.first() {
        None => ReplParse::Complete(script),
        Some(first) if first.incomplete_input => ReplParse::Incomplete(first.clone()),
        // The construct left open at the end is not an error of its own here.
        Some(_) => ReplParse::Error(
            diags
                .into_vec()
                .into_iter()
                .filter(|d| !d.incomplete_input)
                .collect::<Vec<_>>()
                .into(),
        ),
    }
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
    /// Every error found so far: one per failed statement, plus the slips the
    /// parser reads past (`else if`, `!x`) once it has reported them.
    errors: Vec<Diagnostic>,
    /// Lines a lexical error left unreliable (see `Lexed::poisoned_lines`).
    poisoned_lines: Vec<u32>,
    /// The lexer hit end-of-input inside a bracket, so a parse error at the end
    /// only repeats that.
    cut_off: bool,
    /// The name `such name = much …` binds the much function about to be
    /// parsed, so its hints can name it.
    lambda_name: Option<String>,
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
            errors: Vec::new(),
            poisoned_lines: Vec::new(),
            cut_off: false,
            lambda_name: None,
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
            return Err(too_deep(self.path, self.lines, self.current_span()));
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
            let diag = self.unexpected(&kind.describe());
            Err(self.explain_unexpected(Some(&kind), diag))
        }
    }

    fn eat_ident(&mut self, what: &str) -> Result<(String, Span), Diagnostic> {
        let span = self.current_span();
        if let TokenKind::Ident(name) = self.peek() {
            let name = name.clone();
            self.advance();
            Ok((name, span))
        } else {
            Err(self.explain_unexpected(None, self.unexpected(what)))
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

    fn parse_script(&mut self) -> Script {
        let mut stmts = Vec::new();
        while !self.is(&TokenKind::Wow) {
            if self.is(&TokenKind::Eof) {
                let diag = self.missing_wow("script");
                self.report(diag);
                return Script { stmts };
            }
            self.statement_into(&mut stmts, true);
        }
        self.advance(); // wow
                        // The lexer always follows the `wow` line with a Newline.
        if self.is(&TokenKind::Newline) {
            self.advance();
        }
        if !self.is(&TokenKind::Eof) {
            let diag = self
                .diag(
                    codes::AFTER_WOW,
                    self.current_span(),
                    "doge stops reading at wow, so nothing may come after it",
                )
                .with_hint("remove the lines after wow, or move them above it");
            self.report(diag);
        }
        Script { stmts }
    }

    /// Parse a REPL snippet's statements, stopping at end-of-input or a top-level
    /// `wow`. A failed statement is reported and skipped like in a script.
    fn parse_repl_script(&mut self) -> Script {
        let mut stmts = Vec::new();
        while !self.is(&TokenKind::Eof) && !self.is(&TokenKind::Wow) {
            self.statement_into(&mut stmts, true);
        }
        Script { stmts }
    }
}
