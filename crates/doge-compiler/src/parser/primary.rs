//! Primary expressions (literals, names, brackets, `super` calls, interpolated
//! strings) and call arguments: the leaves the operator levels in `expr` build on.

use super::*;
use crate::ast::CompKind;

/// A call's parsed arguments: positional expressions, then `(name, value)`
/// keyword arguments in source order.
type CallArgs = (Vec<Expr>, Vec<(String, Expr)>);

impl Parser<'_> {
    /// Call arguments after the consumed `(`: positional arguments, each maybe a
    /// `many xs` spread, then any keyword arguments `name = value`. A positional
    /// argument may not follow a keyword one, and a keyword name may not repeat
    /// (docs/GRAMMAR.md).
    pub(super) fn parse_call_args(&mut self) -> Result<CallArgs, Diagnostic> {
        let mut args = Vec::new();
        let mut kwargs: Vec<(String, Expr)> = Vec::new();
        let mut kwarg_spans: Vec<Span> = Vec::new();
        loop {
            if self.is(&TokenKind::RParen) {
                break;
            }
            self.reject_star_spread()?;
            // A positional expression never begins with `IDENT =`, so this is a
            // keyword argument.
            if matches!(self.peek(), TokenKind::Ident(_)) && self.peek_next() == &TokenKind::Eq {
                let (name, span) = self.eat_ident("a keyword argument name")?;
                self.eat(TokenKind::Eq)?;
                let value = self.parse_expr()?;
                if let Some(first) = kwargs.iter().position(|(n, _)| n == &name) {
                    return Err(self
                        .diag(
                            codes::KEYWORD_REPEAT,
                            span,
                            format!("keyword argument {name} is given twice"),
                        )
                        .with_label(self.lines, kwarg_spans[first], "first given here")
                        .with_hint("pass each keyword argument once"));
                }
                kwargs.push((name, value));
                kwarg_spans.push(span);
            } else {
                let spread = self.is(&TokenKind::Many);
                if !kwargs.is_empty() {
                    let what = if spread {
                        "a many spread"
                    } else {
                        "a positional argument"
                    };
                    return Err(self
                        .diag(
                            codes::KEYWORD_ORDER,
                            self.current_span(),
                            format!("{what} cannot follow a keyword argument"),
                        )
                        .with_hint("put positional arguments before keyword ones"));
                }
                args.push(if spread {
                    let start = self.current_span();
                    self.advance();
                    let expr = self.parse_expr()?;
                    Expr::Spread {
                        span: start.to(expr.span()),
                        expr: Box::new(expr),
                    }
                } else {
                    self.parse_expr()?
                });
                self.reject_bare_for(TokenKind::RParen)?;
            }
            if self.is(&TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        Ok((args, kwargs))
    }

    /// Turn a lexed interpolated string into an [`Expr::StrInterp`]: literal
    /// segments pass through, and each `{…}` hole's tokens are parsed as a full
    /// expression by a sub-parser. A hole that holds more than one expression is
    /// a diagnostic anchored at the first leftover token.
    pub(super) fn parse_str_interp(
        &mut self,
        segments: Vec<StrSegment>,
        span: Span,
    ) -> Result<Expr, Diagnostic> {
        let mut parts = Vec::with_capacity(segments.len());
        for segment in segments {
            match segment {
                StrSegment::Lit(text) => parts.push(InterpPart::Lit(text)),
                StrSegment::Hole { mut tokens, spec } => {
                    let end_span = tokens.last().map(|t| t.span).unwrap_or(span);
                    let lambda = spec
                        .as_ref()
                        .and(tokens.iter().find(|t| t.kind == TokenKind::Much))
                        .map(|t| t.span);
                    tokens.push(Token {
                        kind: TokenKind::Eof,
                        span: end_span,
                    });
                    let mut sub = self.sub(tokens);
                    let expr = sub.parse_expr();
                    if let (Err(_), Some(at)) = (&expr, lambda) {
                        return Err(self.lambda_in_hole(at));
                    }
                    self.errors.append(&mut sub.errors);
                    let expr = expr?;
                    if !sub.is(&TokenKind::Eof) {
                        return Err(sub.unexpected("one expression in this {…} hole"));
                    }
                    parts.push(InterpPart::Expr(expr, spec));
                }
            }
        }
        Ok(Expr::StrInterp { parts, span })
    }

    /// A `much` function written bare in a `{…}` hole, where its `:` ends the
    /// expression and starts a format spec.
    fn lambda_in_hole(&self, at: Span) -> Diagnostic {
        self.diag(
            codes::LAMBDA_COLON,
            at,
            "in a {…} hole the : after a much function starts a format spec",
        )
        .with_hint("put the much function in parentheses: {(much x: x + 1)(2)}")
    }

    /// `super.method(args)`, with the `super` token at the cursor. `super` on its
    /// own, or a bare `super.field` with no call, is a friendly error.
    fn parse_super(&mut self, span: Span) -> Result<Expr, Diagnostic> {
        self.advance(); // super
        self.eat(TokenKind::Dot).map_err(|_| {
            self.diag(
                codes::SUPER_AS_VALUE,
                span,
                "super only calls a parent method",
            )
            .with_hint("call a parent method: super.init(…)")
        })?;
        let (method, _) = self.eat_ident("a parent method name after super.")?;
        if !self.is(&TokenKind::LParen) {
            return Err(self
                .diag(
                    codes::SUPER_AS_VALUE,
                    self.since(span),
                    "super only calls a parent method",
                )
                .with_hint(format!("call it: super.{method}(…)")));
        }
        self.eat(TokenKind::LParen)?;
        let (args, kwargs) = self.parse_call_args()?;
        self.eat(TokenKind::RParen)?;
        let span = self.since(span);
        Ok(Expr::SuperCall {
            method,
            args,
            kwargs,
            span,
            receiver: Res::Unresolved,
            class: None,
        })
    }

    pub(super) fn parse_primary(&mut self) -> Result<Expr, Diagnostic> {
        let span = self.current_span();
        match self.peek().clone() {
            TokenKind::Int(value) => {
                self.advance();
                Ok(Expr::Int { value, span })
            }
            TokenKind::Float(value) => {
                self.advance();
                Ok(Expr::Float { value, span })
            }
            TokenKind::Str(value) => {
                self.advance();
                Ok(Expr::Str { value, span })
            }
            TokenKind::StrInterp(segments) => {
                self.advance();
                self.parse_str_interp(segments, span)
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr::Bool { value: true, span })
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr::Bool { value: false, span })
            }
            TokenKind::None => {
                self.advance();
                Ok(Expr::None { span })
            }
            TokenKind::Ident(name) => {
                self.advance();
                Ok(Expr::Ident {
                    name,
                    span,
                    res: Res::Unresolved,
                })
            }
            TokenKind::Super => self.parse_super(span),
            TokenKind::Much => self.parse_lambda(span),
            TokenKind::Many => Err(self.spread_lost(span)),
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr()?;
                self.reject_bare_for(TokenKind::RParen)?;
                self.eat(TokenKind::RParen)?;
                Ok(inner)
            }
            TokenKind::LBracket => self.parse_list(span),
            TokenKind::LBrace => self.parse_dict(span),
            TokenKind::Star | TokenKind::StarStar => Err(self
                .unexpected("a value")
                .with_hint("doge has no * spread: join Lists with +, [0] + xs")),
            _ => Err(self
                .unexpected("a value")
                .with_hint("a value is a number, string, name, list, or dict")),
        }
    }

    /// `[a, b]`, or a comprehension when a `for` follows the first item.
    pub(super) fn parse_list(&mut self, span: Span) -> Result<Expr, Diagnostic> {
        self.eat(TokenKind::LBracket)?;
        let mut items = Vec::new();
        loop {
            if self.is(&TokenKind::RBracket) {
                break;
            }
            let item = self.parse_expr()?;
            if items.is_empty() && self.is(&TokenKind::For) {
                let kind = CompKind::List(Box::new(item));
                return self.parse_comprehension(kind, span, TokenKind::RBracket);
            }
            items.push(item);
            if self.is(&TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.eat(TokenKind::RBracket)?;
        let span = self.since(span);
        Ok(Expr::List { items, span })
    }

    /// `{}` is an empty Dict. Otherwise the token after the first item decides:
    /// `:` makes a Dict, anything else a Set, and every later item must agree. A
    /// `for` after the first item makes it a comprehension.
    pub(super) fn parse_dict(&mut self, span: Span) -> Result<Expr, Diagnostic> {
        self.eat(TokenKind::LBrace)?;
        if self.is(&TokenKind::RBrace) {
            self.advance();
            let span = self.since(span);
            return Ok(Expr::Dict {
                entries: Vec::new(),
                span,
            });
        }
        let first = self.parse_expr()?;
        if !self.is(&TokenKind::Colon) {
            return self.parse_set(first, span);
        }
        let mut entries = Vec::new();
        let mut key = first;
        loop {
            self.eat(TokenKind::Colon)?;
            let value = self.parse_expr()?;
            if entries.is_empty() && self.is(&TokenKind::For) {
                let kind = CompKind::Dict {
                    key: Box::new(key),
                    value: Box::new(value),
                };
                return self.parse_comprehension(kind, span, TokenKind::RBrace);
            }
            entries.push((key, value));
            if !self.is(&TokenKind::Comma) {
                break;
            }
            self.advance();
            if self.is(&TokenKind::RBrace) {
                break;
            }
            key = self.parse_expr()?;
            if !self.is(&TokenKind::Colon) {
                return Err(self.mixed_braces(key.span(), "a Dict (key: value)", "has no :"));
            }
        }
        self.eat(TokenKind::RBrace)?;
        let span = self.since(span);
        Ok(Expr::Dict { entries, span })
    }

    fn parse_set(&mut self, first: Expr, span: Span) -> Result<Expr, Diagnostic> {
        if self.is(&TokenKind::For) {
            let kind = CompKind::Set(Box::new(first));
            return self.parse_comprehension(kind, span, TokenKind::RBrace);
        }
        let mut items = vec![first];
        while self.is(&TokenKind::Comma) {
            self.advance();
            if self.is(&TokenKind::RBrace) {
                break;
            }
            let item = self.parse_expr()?;
            if self.is(&TokenKind::Colon) {
                return Err(self.mixed_braces(item.span(), "a Set", "has a key and a value"));
            }
            items.push(item);
        }
        self.eat(TokenKind::RBrace)?;
        let span = self.since(span);
        Ok(Expr::Set { items, span })
    }

    fn mixed_braces(&self, item: Span, started: &str, problem: &str) -> Diagnostic {
        self.diag(
            codes::MIXED_BRACES,
            item,
            format!("this {{...}} started as {started}, but this item {problem}"),
        )
        .with_hint("give every item a key, or drop every : for a Set")
    }
}
