use super::*;

/// A destructuring header's binding names, its `many` collector, and where each
/// of them (names, then collector) is written.
pub(super) type TargetNames = (Vec<String>, Option<String>, Vec<Span>);

impl Parser<'_> {
    /// Finish a destructuring assignment once a `,` after the first target has
    /// revealed it: collect the remaining targets (with an optional trailing
    /// `many` collector), reject an augmented operator (destructuring is `=`
    /// only), then bind the comma-list right-hand side. `flavored` records a
    /// leading `very`.
    pub(super) fn finish_multi_assign(
        &mut self,
        first: Expr,
        flavored: bool,
        span: Span,
    ) -> Result<Stmt, Diagnostic> {
        let (targets, rest) = self.parse_target_exprs(first)?;
        if let TokenKind::AugAssign(_) = self.peek() {
            return Err(self
                .diag(
                    codes::AUGMENTED_MULTI_TARGET,
                    self.current_span(),
                    "augmented assignment takes a single target",
                )
                .with_hint("split it up, e.g. a = a + 1 on its own line"));
        }
        self.expect_destructure_eq()?;
        let value = self.parse_assign_rhs(true)?;
        self.eat(TokenKind::Newline)?;
        for target in &targets {
            self.require_target(target)?;
        }
        if let Some(rest) = &rest {
            self.require_target(rest)?;
        }
        Ok(Stmt::Assign {
            targets,
            rest,
            expr: value,
            op: None,
            flavored,
            span,
        })
    }

    pub(super) fn require_target(&self, expr: &Expr) -> Result<(), Diagnostic> {
        match expr {
            Expr::Ident { .. } | Expr::Index { .. } | Expr::Attr { .. } => Ok(()),
            other => Err(self
                .diag(
                    codes::NOT_A_TARGET,
                    other.span(),
                    "doge cannot assign to this",
                )
                .with_hint("assign to a name, an item like xs[0], or a field like x.name")),
        }
    }

    /// The remaining names of a destructuring `such`/`for` header, given the
    /// already-consumed `first` name and the `,` that follows it: each further
    /// comma-separated name, then an optional trailing `many rest` collector that
    /// must be the last target. Used where every target is a plain binding name.
    pub(super) fn parse_target_names(
        &mut self,
        first: (String, Span),
    ) -> Result<TargetNames, Diagnostic> {
        let mut spans = vec![first.1];
        let mut names = vec![first.0];
        let mut rest = None;
        while self.is(&TokenKind::Comma) {
            self.advance();
            if self.is(&TokenKind::Many) {
                self.advance();
                let (name, span) = self.eat_ident("a name after many")?;
                rest = Some(name);
                spans.push(span);
                self.reject_target_after_collector()?;
                break;
            }
            let (name, span) = self.eat_ident("a name after the comma")?;
            names.push(name);
            spans.push(span);
        }
        Ok((names, rest, spans))
    }

    /// Like [`Self::parse_target_names`] but for a reassignment, where each target is a
    /// full assignable expression (`a`, `xs[0]`, `dog.name`) rather than a plain
    /// name. `require_target` validates each one at the call site.
    fn parse_target_exprs(&mut self, first: Expr) -> Result<(Vec<Expr>, Option<Expr>), Diagnostic> {
        let mut targets = vec![first];
        let mut rest = None;
        while self.is(&TokenKind::Comma) {
            self.advance();
            if self.is(&TokenKind::Many) {
                self.advance();
                rest = Some(self.parse_expr()?);
                self.reject_target_after_collector()?;
                break;
            }
            targets.push(self.parse_expr()?);
        }
        Ok((targets, rest))
    }

    /// A `many rest` collector must be the final target: a `,` after it is an
    /// error, mirroring the same rule on a `much rest` function parameter.
    fn reject_target_after_collector(&self) -> Result<(), Diagnostic> {
        if self.is(&TokenKind::Comma) {
            return Err(self
                .diag(
                    codes::REST_NOT_LAST,
                    self.current_span(),
                    "the many collector must be the last target",
                )
                .with_hint("put many rest at the end of the target list"));
        }
        Ok(())
    }

    /// The right-hand side of an assignment. In a multiple-assignment position
    /// (`multi`), a comma-separated list of values builds an implicit List, so
    /// `a, b = b, a` swaps; a single value is returned as-is (unpacked at
    /// runtime). Outside multiple assignment a trailing comma is an error, so
    /// `such x = 1, 2` stays rejected rather than silently building a List.
    pub(super) fn parse_assign_rhs(&mut self, multi: bool) -> Result<Expr, Diagnostic> {
        let first = self.parse_expr()?;
        if !self.is(&TokenKind::Comma) {
            return Ok(first);
        }
        if !multi {
            return Err(self
                .diag(
                    codes::EXTRA_VALUES,
                    self.current_span(),
                    "doge sees extra values but only one name to hold them",
                )
                .with_hint("give the left side matching names, or wrap the values in [ ]"));
        }
        let mut items = vec![first];
        while self.is(&TokenKind::Comma) {
            self.advance();
            items.push(self.parse_expr()?);
        }
        let span = items[0].span().to(self.prev);
        Ok(Expr::List { items, span })
    }

    /// A destructuring header's target list must be followed by `=` and values.
    pub(super) fn expect_destructure_eq(&mut self) -> Result<(), Diagnostic> {
        if !self.is(&TokenKind::Eq) {
            return Err(self
                .diag(
                    codes::UNPACK_WITHOUT_VALUES,
                    self.current_span(),
                    "a destructuring assignment needs = and values",
                )
                .with_hint("give matching values, e.g. a, b = [1, 2]"));
        }
        self.advance();
        Ok(())
    }

    /// A function header's parameter list (after the `much`): comma-separated
    /// parameters, each optionally `name = literal`, with an optional trailing
    /// `many rest` variadic. Required parameters must precede defaulted ones, and
    /// the variadic must come last (docs/GRAMMAR.md).
    pub(super) fn parse_params(&mut self) -> Result<Params, Diagnostic> {
        let mut params: Vec<Param> = Vec::new();
        let mut vararg: Option<String> = None;
        loop {
            if self.is(&TokenKind::Many) {
                self.advance();
                let (name, _) = self.eat_ident("a name after many")?;
                vararg = Some(name);
                if self.is(&TokenKind::Comma) {
                    return Err(self
                        .diag(
                            codes::REST_NOT_LAST,
                            self.current_span(),
                            "the many parameter must be the last one",
                        )
                        .with_hint("put many rest at the end of the parameter list"));
                }
                break;
            }
            let (name, span) = self.eat_ident("a parameter name")?;
            let default = if self.is(&TokenKind::Eq) {
                self.advance();
                let expr = self.parse_expr()?;
                self.require_literal(&expr)?;
                Some(expr)
            } else {
                if params.last().is_some_and(|p| p.default.is_some()) {
                    return Err(self
                        .diag(
                            codes::DEFAULT_ORDER,
                            span,
                            "a parameter with no default cannot follow one with a default",
                        )
                        .with_hint("move defaulted parameters to the end of the list"));
                }
                None
            };
            params.push(Param {
                name,
                default,
                span,
            });
            if self.is(&TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        Ok(Params { params, vararg })
    }

    /// A default parameter value must be a literal: a number, string, bool,
    /// `none`, a unary minus on a number, or a list/dict of literals. This keeps a
    /// default free of names and side effects, so it is evaluated fresh at every
    /// call (docs/SYNTAX.md §6).
    pub(super) fn require_literal(&self, expr: &Expr) -> Result<(), Diagnostic> {
        let ok = match expr {
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Str { .. }
            | Expr::Bool { .. }
            | Expr::None { .. } => true,
            Expr::Unary {
                op: UnOp::Neg,
                operand,
                ..
            } => matches!(operand.as_ref(), Expr::Int { .. } | Expr::Float { .. }),
            Expr::List { items, .. } | Expr::Set { items, .. } => {
                for item in items {
                    self.require_literal(item)?;
                }
                true
            }
            Expr::Dict { entries, .. } => {
                for (key, value) in entries {
                    self.require_literal(key)?;
                    self.require_literal(value)?;
                }
                true
            }
            _ => false,
        };
        if ok {
            Ok(())
        } else {
            Err(self
                .diag(
                    codes::DEFAULT_NOT_LITERAL,
                    expr.span(),
                    "a default parameter value must be a literal",
                )
                .with_hint("use a fixed value like 0, \"hi\", true, none, or [ ]"))
        }
    }
}
