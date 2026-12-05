use super::*;

const LOGIC_LEVELS: &[&[(TokenKind, BinOp)]] = &[
    &[(TokenKind::Or, BinOp::Or)],
    &[(TokenKind::And, BinOp::And)],
];

/// Bitwise binds looser than `+`/`-`: `|`, `^`, `&`, then the shifts.
const ARITH_LEVELS: &[&[(TokenKind, BinOp)]] = &[
    &[(TokenKind::Pipe, BinOp::BitOr)],
    &[(TokenKind::Caret, BinOp::BitXor)],
    &[(TokenKind::Amp, BinOp::BitAnd)],
    &[(TokenKind::Shl, BinOp::Shl), (TokenKind::Shr, BinOp::Shr)],
    &[
        (TokenKind::Plus, BinOp::Add),
        (TokenKind::Minus, BinOp::Sub),
    ],
    &[
        (TokenKind::Star, BinOp::Mul),
        (TokenKind::Slash, BinOp::Div),
        (TokenKind::SlashSlash, BinOp::FloorDiv),
        (TokenKind::Percent, BinOp::Rem),
    ],
];

impl Parser<'_> {
    pub(super) fn parse_expr(&mut self) -> Result<Expr, Diagnostic> {
        self.nested(Self::parse_ternary)
    }

    /// `then if cond else otherwise`. The
    /// condition and the `then` value are `or`-level; the `else` branch recurses
    /// so `a if p else b if q else c` nests to the right.
    pub(super) fn parse_ternary(&mut self) -> Result<Expr, Diagnostic> {
        let then = self.parse_or()?;
        if self.is(&TokenKind::If) {
            self.advance();
            let cond = self.parse_or()?;
            if self.is(&TokenKind::For) {
                return Err(self
                    .diag(
                        codes::FILTER_MISPLACED,
                        self.current_span(),
                        "a comprehension's filter goes after its for clause, not before it",
                    )
                    .with_hint("[x for x in xs if x > 0]"));
            }
            self.eat(TokenKind::Else).map_err(|_| {
                self.diag(
                    codes::HALF_TERNARY,
                    self.current_span(),
                    "this a if b needs an else branch",
                )
                .with_hint("a if cond else b (the else is required)")
            })?;
            let otherwise = self.nested(Self::parse_ternary)?;
            let span = then.span().to(otherwise.span());
            Ok(Expr::Ternary {
                cond: Box::new(cond),
                then: Box::new(then),
                otherwise: Box::new(otherwise),
                span,
            })
        } else {
            Ok(then)
        }
    }

    pub(super) fn parse_or(&mut self) -> Result<Expr, Diagnostic> {
        self.parse_binary(LOGIC_LEVELS, Self::parse_not)
    }

    /// One left-associative operator level per `levels` entry, loosest first:
    /// each level's operands are the next level, and the tightest level's
    /// operands are `operand`.
    fn parse_binary(
        &mut self,
        levels: &[&[(TokenKind, BinOp)]],
        operand: fn(&mut Self) -> Result<Expr, Diagnostic>,
    ) -> Result<Expr, Diagnostic> {
        let Some((ops, tighter)) = levels.split_first() else {
            return operand(self);
        };
        let mut lhs = self.parse_binary(tighter, operand)?;
        while let Some(op) = ops
            .iter()
            .find(|(kind, _)| self.is(kind))
            .map(|&(_, op)| op)
        {
            self.advance();
            let rhs = self.parse_binary(tighter, operand)?;
            let span = lhs.span().to(rhs.span());
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            };
        }
        Ok(lhs)
    }

    /// `not x`. A `!x` is reported with its doge spelling and read as `not x`.
    pub(super) fn parse_not(&mut self) -> Result<Expr, Diagnostic> {
        if self.is(&TokenKind::Bang) {
            let bang = self.current_span();
            let glued = self.tokens[self.pos + 1].span.start == bang.end;
            let diag = self
                .diag(codes::FOREIGN_SYNTAX, bang, "doge writes ! as not")
                .with_suggestion(
                    self.lines,
                    bang,
                    if glued { "not " } else { "not" },
                    "write not",
                );
            self.errors.push(diag);
        }
        if self.is(&TokenKind::Not) || self.is(&TokenKind::Bang) {
            let start = self.current_span();
            self.advance();
            let operand = self.nested(Self::parse_not)?;
            let span = start.to(operand.span());
            Ok(Expr::Unary {
                op: UnOp::Not,
                operand: Box::new(operand),
                span,
            })
        } else {
            self.parse_comparison()
        }
    }

    pub(super) fn parse_comparison(&mut self) -> Result<Expr, Diagnostic> {
        let lhs = self.parse_arith()?;
        if let Some((op, tokens)) = self.peek_comparison() {
            for _ in 0..tokens {
                self.advance();
            }
            let rhs = self.parse_arith()?;
            // Non-chaining: `1 < x < 10` is a friendly error.
            if self.peek_comparison().is_some() {
                return Err(self
                    .diag(
                        codes::CHAINED_COMPARISON,
                        self.current_span(),
                        "doge does not chain comparisons like this",
                    )
                    .with_hint("use and: 1 < x and x < 10"));
            }
            let span = lhs.span().to(rhs.span());
            Ok(Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                span,
            })
        } else {
            Ok(lhs)
        }
    }

    /// The comparison operator at the cursor and how many tokens it spans, or
    /// `None`. All single-token operators span one; the membership `not in`
    /// spans two (`not` immediately followed by `in`).
    fn peek_comparison(&self) -> Option<(BinOp, usize)> {
        if let Some(op) = comparison_op(self.peek()) {
            return Some((op, 1));
        }
        if self.is(&TokenKind::Not) && self.peek_next() == &TokenKind::In {
            return Some((BinOp::NotIn, 2));
        }
        None
    }

    pub(super) fn parse_arith(&mut self) -> Result<Expr, Diagnostic> {
        self.parse_binary(ARITH_LEVELS, Self::parse_unary)
    }

    pub(super) fn parse_unary(&mut self) -> Result<Expr, Diagnostic> {
        let op = match self.peek() {
            TokenKind::Minus => UnOp::Neg,
            TokenKind::Tilde => UnOp::BitNot,
            _ => return self.parse_power(),
        };
        let start = self.current_span();
        self.advance();
        let operand = self.nested(Self::parse_unary)?;
        let span = start.to(operand.span());
        Ok(Expr::Unary {
            op,
            operand: Box::new(operand),
            span,
        })
    }

    /// `base ** exponent`: right-associative, and binding tighter than unary on
    /// its left (`-2 ** 2` is `-(2 ** 2)`) but looser on its right, since the
    /// exponent is a full unary expression (`2 ** -1`).
    pub(super) fn parse_power(&mut self) -> Result<Expr, Diagnostic> {
        let base = self.parse_postfix()?;
        if self.is(&TokenKind::StarStar) {
            self.advance();
            let exponent = self.nested(Self::parse_unary)?;
            let span = base.span().to(exponent.span());
            Ok(Expr::Binary {
                op: BinOp::Pow,
                lhs: Box::new(base),
                rhs: Box::new(exponent),
                span,
            })
        } else {
            Ok(base)
        }
    }

    pub(super) fn parse_postfix(&mut self) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek() {
                TokenKind::LParen => {
                    self.advance();
                    let (args, kwargs) = self.parse_call_args()?;
                    self.eat(TokenKind::RParen)?;
                    let span = self.since(expr.span());
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        args,
                        kwargs,
                        span,
                    };
                }
                TokenKind::LBracket => {
                    self.advance();
                    expr = self.parse_subscript(expr)?;
                }
                TokenKind::Dot => {
                    self.advance();
                    let (name, name_span) = self
                        .eat_ident("a field or method name after .")
                        .map_err(|diag| {
                            diag.with_hint("write a field or method name after the ., or remove it")
                        })?;
                    let span = expr.span().to(name_span);
                    expr = Expr::Attr {
                        obj: Box::new(expr),
                        name,
                        span,
                    };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    /// The subscript after a consumed `[`: a plain index `obj[e]`, or a slice
    /// `obj[start:end:step]` where every part is optional. The opening `[` is
    /// already eaten; this consumes through the closing `]`.
    pub(super) fn parse_subscript(&mut self, obj: Expr) -> Result<Expr, Diagnostic> {
        // No leading `:` means a start expression is present. `obj[]` reaches
        // parse_expr on `]` and yields the usual "expected a value" error.
        let start = if self.is(&TokenKind::Colon) {
            None
        } else {
            Some(Box::new(self.parse_expr()?))
        };

        if !self.is(&TokenKind::Colon) {
            self.eat(TokenKind::RBracket)?;
            let index = start.expect("compiler bug: a non-slice subscript has a start expr");
            let span = self.since(obj.span());
            return Ok(Expr::Index {
                obj: Box::new(obj),
                index,
                span,
            });
        }

        self.advance(); // first ':'
        let end = if self.is(&TokenKind::Colon) || self.is(&TokenKind::RBracket) {
            None
        } else {
            Some(Box::new(self.parse_expr()?))
        };
        let step = if self.is(&TokenKind::Colon) {
            self.advance(); // second ':'
            if self.is(&TokenKind::RBracket) {
                None
            } else {
                Some(Box::new(self.parse_expr()?))
            }
        } else {
            None
        };
        self.eat(TokenKind::RBracket)?;
        let span = self.since(obj.span());
        Ok(Expr::Slice {
            obj: Box::new(obj),
            start,
            end,
            step,
            span,
        })
    }
}

fn comparison_op(kind: &TokenKind) -> Option<BinOp> {
    match kind {
        TokenKind::EqEq => Some(BinOp::Eq),
        TokenKind::NotEq => Some(BinOp::NotEq),
        TokenKind::Lt => Some(BinOp::Lt),
        TokenKind::LtEq => Some(BinOp::LtEq),
        TokenKind::Gt => Some(BinOp::Gt),
        TokenKind::GtEq => Some(BinOp::GtEq),
        TokenKind::In => Some(BinOp::In),
        _ => None,
    }
}
