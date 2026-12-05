//! The expressions with a frame of their own: `much params: body` lambdas, and
//! the `for … in … if …` clauses that turn a bracket into a comprehension.

use super::*;
use crate::ast::{CompClause, CompFor, CompKind};
use crate::token::TokenKind;

impl Parser<'_> {
    /// `much params: body` or `much: body`, with `much` at the cursor. The body
    /// is one expression and as greedy as any: parentheses end it early.
    pub(super) fn parse_lambda(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        let name = self.lambda_name.take();
        self.advance(); // much
        let params = if self.is(&TokenKind::Colon) {
            Params::default()
        } else {
            self.parse_params()?
        };
        if !self.is(&TokenKind::Colon) {
            return Err(self
                .diag(
                    codes::LAMBDA_COLON,
                    self.current_span(),
                    "doge expected : after this much function's parameters",
                )
                .with_hint("much x: x + 1"));
        }
        self.advance();
        if let Some(word) = statement_word(self.peek()) {
            let diag = self.inline_statement(
                self.current_span(),
                &format!("{word} is a statement"),
                (&params, name.as_deref()),
            );
            return Err(match self.drop_return() {
                Some(word) => diag.with_suggestion(
                    self.lines,
                    word,
                    "",
                    "a much function returns its one expression: drop return",
                ),
                None => diag,
            });
        }
        let body = self.parse_expr()?;
        if matches!(self.peek(), TokenKind::Eq | TokenKind::AugAssign(_)) {
            let what = "an assignment is a statement";
            let span = self.current_span();
            return Err(self.inline_statement(span, what, (&params, name.as_deref())));
        }
        let span = self.since(start);
        Ok(Expr::Lambda {
            params,
            body: Box::new(body),
            span,
            frame: Box::default(),
        })
    }

    /// A statement where a much function's one expression belongs; the hint
    /// writes the function with `params` out in full, under the `name` it is
    /// bound to, if any.
    fn inline_statement(
        &self,
        span: Span,
        what: &str,
        (params, name): (&Params, Option<&str>),
    ) -> Diagnostic {
        self.diag(
            codes::LAMBDA_STATEMENT,
            span,
            format!("a much function holds one expression, and {what}"),
        )
        .with_hint(format!(
            "give it a name and a body: {} … wow",
            params.header(name.unwrap_or("action"))
        ))
    }

    /// With `return value` at the cursor on one line, the `return ` to delete.
    fn drop_return(&self) -> Option<Span> {
        let word = self.current_span();
        let next = self.tokens.get(self.pos + 1)?;
        let value = !matches!(
            next.kind,
            TokenKind::Newline
                | TokenKind::Eof
                | TokenKind::Comma
                | TokenKind::RParen
                | TokenKind::RBracket
                | TokenKind::RBrace
        );
        let returns = matches!(self.peek(), TokenKind::Return);
        (returns && value && next.span.line == word.line).then_some(Span {
            end: next.span.start,
            end_col: next.span.col,
            ..word
        })
    }

    /// The clauses of a comprehension, with its first `for` at the cursor: any
    /// mix of `for` clauses and `if` filters. An iterable and a filter are
    /// `or`-level, so a following `if` is a filter, not a ternary.
    pub(super) fn parse_comprehension(
        &mut self,
        kind: CompKind,
        start: Span,
        close: TokenKind,
    ) -> Result<Expr, Diagnostic> {
        let mut clauses = Vec::new();
        loop {
            if self.is(&TokenKind::For) {
                clauses.push(CompClause::For(self.parse_comp_for()?));
            } else if self.is(&TokenKind::If) {
                self.advance();
                clauses.push(CompClause::If(self.nested(Self::parse_or)?));
            } else {
                break;
            }
        }
        self.eat(close)?;
        let span = self.since(start);
        Ok(Expr::Comprehension {
            kind,
            clauses,
            span,
            frame: Box::default(),
        })
    }

    fn parse_comp_for(&mut self) -> Result<CompFor, Diagnostic> {
        let start = self.current_span();
        self.advance(); // for
        let first = self.eat_ident("a loop variable after for")?;
        let (vars, rest, var_spans) = if self.is(&TokenKind::Comma) {
            self.parse_target_names(first)?
        } else {
            (vec![first.0], None, vec![first.1])
        };
        self.eat(TokenKind::In)?;
        let iter = self.nested(Self::parse_or)?;
        Ok(CompFor {
            vars,
            rest,
            span: start.to(iter.span()),
            iter,
            var_spans,
            slots: Vec::new(),
        })
    }

    /// A `for` after an expression in parentheses, where `close` is due: doge
    /// has comprehensions only inside `[ ]` and `{ }`.
    pub(super) fn reject_bare_for(&self, close: TokenKind) -> Result<(), Diagnostic> {
        if !self.is(&TokenKind::For) {
            return Ok(());
        }
        Err(self
            .unexpected(&close.describe())
            .with_hint("a comprehension needs brackets: [x for x in xs]"))
    }

    /// `many` where no call's arguments are: a spread exists only there.
    pub(super) fn spread_lost(&self, span: Span) -> Diagnostic {
        self.diag(
            codes::SPREAD_LOST,
            span,
            "many spreads a List into a call's arguments, and this is no call",
        )
        .with_hint("join Lists with +: [0] + xs")
    }
}

/// The keyword at the start of a statement that no expression starts with.
fn statement_word(kind: &TokenKind) -> Option<String> {
    matches!(
        kind,
        TokenKind::Bark
            | TokenKind::Return
            | TokenKind::Such
            | TokenKind::So
            | TokenKind::Very
            | TokenKind::Bonk
            | TokenKind::Amaze
            | TokenKind::Bork
            | TokenKind::Continue
            | TokenKind::Pls
            | TokenKind::If
            | TokenKind::For
            | TokenKind::While
    )
    .then(|| kind.describe())
}
