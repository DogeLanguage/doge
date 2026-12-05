//! Compound statements: `if`/`elif`/`else`, `for`, `while`, and `pls`/`oh no`/`anyway`,
//! with their headers and the indented blocks they own.

use super::*;

impl Parser<'_> {
    pub(super) fn parse_pls(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::Pls)?;
        if self.is(&TokenKind::Colon) {
            let colon = self.current_span();
            return Err(self.unexpected("a line end").with_suggestion(
                self.lines,
                colon,
                "",
                "pls takes no colon: remove it",
            ));
        }
        let body = self.parse_block()?;
        let catch = if self.is(&TokenKind::OhNo) {
            Some(self.parse_catch()?)
        } else {
            None
        };
        let cleanup = if self.is(&TokenKind::Anyway) {
            Some(self.parse_anyway()?)
        } else {
            None
        };
        if catch.is_none() && cleanup.is_none() {
            self.foreign_statement()?;
            return Err(self
                .diag(
                    codes::PLS_ALONE,
                    span,
                    "a pls block needs an oh no or an anyway after it",
                )
                .with_hint("add oh no err! or anyway below the block"));
        }
        Ok(Stmt::Try {
            body,
            catch,
            cleanup,
            span,
        })
    }

    /// `oh no [name]!` and the handler block.
    fn parse_catch(&mut self) -> Result<Catch, Diagnostic> {
        let oh_no = self.current_span();
        self.eat(TokenKind::OhNo)?;
        let (name, span) = if self.is(&TokenKind::Bang) || self.is(&TokenKind::Colon) {
            (None, oh_no)
        } else {
            let (name, span) = self.eat_ident("the caught error's name, or !, after oh no")?;
            (Some(name), span)
        };
        if self.is(&TokenKind::Colon) {
            let colon = self.current_span();
            let header = match &name {
                Some(name) => format!("oh no {name}!"),
                None => "oh no!".to_string(),
            };
            return Err(self.unexpected("!").with_suggestion(
                self.lines,
                colon,
                "!",
                format!("oh no ends with !: {header}"),
            ));
        }
        self.eat(TokenKind::Bang)?;
        let body = self.parse_block()?;
        Ok(Catch {
            name,
            span,
            slot: Res::Unresolved,
            body,
        })
    }

    /// `anyway` and its block, which opens bare like `pls`.
    fn parse_anyway(&mut self) -> Result<Vec<Stmt>, Diagnostic> {
        self.eat(TokenKind::Anyway)?;
        if self.is(&TokenKind::Colon) {
            let colon = self.current_span();
            return Err(self
                .diag(
                    codes::ANYWAY_COLON,
                    colon,
                    "anyway opens its block bare, like pls",
                )
                .with_suggestion(self.lines, colon, "", "drop the :"));
        }
        self.parse_block()
    }

    pub(super) fn parse_if(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::If)?;
        let mut branches = Vec::new();
        let cond = self.parse_condition()?;
        self.eat_header_colon()?;
        let body = self.parse_block()?;
        branches.push((cond, body));

        loop {
            if self.is(&TokenKind::Else) && self.peek_next() == &TokenKind::If {
                let both = self.current_span().to(self.tokens[self.pos + 1].span);
                let diag = self
                    .diag(codes::FOREIGN_SYNTAX, both, "doge spells else if as elif")
                    .with_suggestion(self.lines, both, "elif", "write elif");
                self.errors.push(diag);
                self.advance();
            } else if !self.is(&TokenKind::Elif) {
                break;
            }
            self.advance();
            let cond = self.parse_condition()?;
            self.eat_header_colon()?;
            let body = self.parse_block()?;
            branches.push((cond, body));
        }

        let else_body = if self.is(&TokenKind::Else) {
            self.advance();
            self.eat_header_colon()?;
            Some(self.parse_block()?)
        } else {
            None
        };

        Ok(Stmt::If {
            branches,
            else_body,
            span,
        })
    }

    pub(super) fn parse_for(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::For)?;
        let first = self.eat_ident("a loop variable after for")?;
        let (vars, rest, var_spans) = if self.is(&TokenKind::Comma) {
            self.parse_target_names(first)?
        } else {
            (vec![first.0], None, vec![first.1])
        };
        self.eat(TokenKind::In)?;
        let iter = self.parse_expr()?;
        self.eat_header_colon()?;
        let body = self.parse_block()?;
        Ok(Stmt::For {
            vars,
            rest,
            iter,
            body,
            span,
            var_spans,
            slots: Vec::new(),
            fresh: Vec::new(),
        })
    }

    pub(super) fn parse_while(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::While)?;
        let cond = self.parse_condition()?;
        self.eat_header_colon()?;
        let body = self.parse_block()?;
        Ok(Stmt::While {
            cond,
            body,
            span,
            fresh: Vec::new(),
        })
    }

    /// An `if`/`elif`/`while` condition. A lone `=` where `==` was meant is
    /// reported and read as `==`, so the rest of the statement still parses.
    fn parse_condition(&mut self) -> Result<Expr, Diagnostic> {
        let cond = self.parse_expr()?;
        if !self.is(&TokenKind::Eq) {
            return Ok(cond);
        }
        let eq = self.current_span();
        let diag = self
            .diag(
                codes::FOREIGN_SYNTAX,
                eq,
                "a condition compares with ==, and = only assigns",
            )
            .with_suggestion(self.lines, eq, "==", "write ==");
        self.errors.push(diag);
        self.advance();
        let rhs = self.parse_expr()?;
        let span = cond.span().to(rhs.span());
        Ok(Expr::Binary {
            op: BinOp::Eq,
            lhs: Box::new(cond),
            rhs: Box::new(rhs),
            span,
        })
    }

    /// The `:` ending a block header. A `{` there is another language's block,
    /// and a header that just stops needs the colon added.
    pub(super) fn eat_header_colon(&mut self) -> Result<(), Diagnostic> {
        match self.peek() {
            TokenKind::Colon => {
                self.advance();
                Ok(())
            }
            TokenKind::LBrace => Err(self
                .diag(
                    codes::FOREIGN_SYNTAX,
                    self.current_span(),
                    "doge opens a block with : and indentation, not {",
                )
                .with_hint("end the line with :, indent the body below it, and drop the braces")),
            TokenKind::Newline => {
                let end = self.prev;
                let at = Span::on_line(end.end_line, end.end_col as usize, end.end as usize, 0, 0);
                Err(self.unexpected(":").with_suggestion(
                    self.lines,
                    at,
                    ":",
                    "end the header with :",
                ))
            }
            _ => Err(self.explain_unexpected(Some(&TokenKind::Colon), self.unexpected(":"))),
        }
    }

    /// A block: `NEWLINE INDENT { statement } DEDENT` (docs/GRAMMAR.md).
    pub(super) fn parse_block(&mut self) -> Result<Vec<Stmt>, Diagnostic> {
        if !self.is(&TokenKind::Newline) {
            return Err(self
                .unexpected("a line end")
                .with_hint("start the block on the next line, indented"));
        }
        self.advance();
        self.eat(TokenKind::Indent).map_err(|_| {
            self.diag(
                codes::MISSING_BLOCK,
                self.current_span(),
                "doge expected an indented block here",
            )
            .with_hint("indent the body with spaces")
        })?;
        self.nested(|parser| {
            let mut stmts = Vec::new();
            while !parser.is(&TokenKind::Dedent) {
                if parser.is(&TokenKind::Eof) {
                    // The lexer balances every Indent with a Dedent, so this only
                    // fires on a genuinely truncated stream; treat it as end early.
                    return Err(parser.missing_wow("block"));
                }
                parser.statement_into(&mut stmts, false);
            }
            parser.eat(TokenKind::Dedent)?;
            Ok(stmts)
        })
    }
}
