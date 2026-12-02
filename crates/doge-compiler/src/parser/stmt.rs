use super::*;

impl Parser {
    pub(super) fn parse_statement(&mut self) -> Result<Stmt, Diagnostic> {
        match self.peek() {
            TokenKind::Such => self.parse_such(),
            TokenKind::So => self.parse_so(),
            TokenKind::Many => self.parse_many(),
            TokenKind::Very => self.parse_very(),
            TokenKind::Pls => self.parse_pls(),
            TokenKind::If => self.parse_if(),
            TokenKind::For => self.parse_for(),
            TokenKind::While => self.parse_while(),
            TokenKind::Bark => self.parse_bark(),
            TokenKind::Bonk => self.parse_bonk(),
            TokenKind::Return => self.parse_return(),
            TokenKind::Bork => {
                let span = self.current_span();
                self.advance();
                self.eat(TokenKind::Newline)?;
                Ok(Stmt::Bork { span })
            }
            TokenKind::Continue => {
                let span = self.current_span();
                self.advance();
                self.eat(TokenKind::Newline)?;
                Ok(Stmt::Continue { span })
            }
            TokenKind::Def => {
                Err(self.python_habit("no def here", "such greet much name: is the way"))
            }
            TokenKind::Class => Err(self.python_habit("no class here", "many Name: is the way")),
            TokenKind::Amaze => self.parse_amaze(),
            _ => self.parse_expr_or_assign(),
        }
    }

    /// `such` is contextual: `such NAME =` is a variable, `such NAME :` or
    /// `such NAME much …:` is a function definition (docs/GRAMMAR.md).
    pub(super) fn parse_such(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::Such)?;
        let (name, _) = self.eat_ident("a name after such")?;

        // `such a, b = …` — a destructuring declaration. A name list is always a
        // declaration (a function has a single name), so `=` and values follow.
        if self.is(&TokenKind::Comma) {
            let (names, rest) = self.parse_target_names(name)?;
            self.expect_destructure_eq()?;
            let expr = self.parse_assign_rhs(true)?;
            self.eat(TokenKind::Newline)?;
            return Ok(Stmt::Decl {
                names,
                rest,
                expr,
                span,
            });
        }

        match self.peek() {
            TokenKind::Eq => {
                self.advance();
                let expr = self.parse_assign_rhs(false)?;
                self.eat(TokenKind::Newline)?;
                Ok(Stmt::Decl {
                    names: vec![name],
                    rest: None,
                    expr,
                    span,
                })
            }
            TokenKind::Much | TokenKind::Colon => {
                let mut params = Params::default();
                if self.is(&TokenKind::Much) {
                    self.advance();
                    params = self.parse_params()?;
                }
                self.eat(TokenKind::Colon)?;
                let body = self.parse_block()?;
                if !self.is(&TokenKind::Wow) {
                    return Err(self.missing_wow(self.current_span(), "function"));
                }
                self.advance(); // wow
                self.eat(TokenKind::Newline)?;
                Ok(Stmt::FuncDef {
                    name,
                    params,
                    body,
                    span,
                })
            }
            _ => {
                let bad = self.current_span();
                Err(self
                    .diag(
                        bad,
                        format!("after such {name}, doge expects = (a variable) or : (a function)"),
                    )
                    .with_hint("such x = 1  —  or  —  such greet much name:"))
            }
        }
    }

    /// `so` is contextual: `so NAME =` is a constant, bare `so NAME` is an
    /// import, and `so "path/to/mod.doge"` is a string-path import
    /// (docs/GRAMMAR.md).
    pub(super) fn parse_so(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::So)?;

        if let TokenKind::Str(_) | TokenKind::StrInterp(_) = self.peek() {
            return self.parse_path_import(span);
        }

        let (name, _) = self.eat_ident("a name after so")?;
        match self.peek() {
            TokenKind::Eq => {
                self.advance();
                let expr = self.parse_expr()?;
                self.eat(TokenKind::Newline)?;
                Ok(Stmt::ConstDecl { name, expr, span })
            }
            TokenKind::Newline => {
                self.advance();
                Ok(Stmt::Import {
                    module: name,
                    path: None,
                    span,
                })
            }
            _ => {
                let bad = self.current_span();
                Err(self
                    .diag(
                        bad,
                        format!("after so {name}, doge expects = (a constant) or a line end (an import)"),
                    )
                    .with_hint("so PI = 3.14  —  so math  —  or  —  so \"lib/utils.doge\""))
            }
        }
    }

    /// `so "path/to/mod.doge"` — a string-path import. The path is relative to the
    /// importing file, must end in `.doge`, use `/` separators, and have a stem
    /// that is a valid identifier (which becomes the module's binding name).
    fn parse_path_import(&mut self, span: Span) -> Result<Stmt, Diagnostic> {
        let str_span = self.current_span();
        let TokenKind::Str(raw) = self.advance().kind else {
            return Err(self
                .diag(
                    str_span,
                    "an import path is a plain string, not an interpolated one",
                )
                .with_headline("very import. much confuse.")
                .with_hint("write a fixed path — so \"lib/utils.doge\""));
        };
        self.eat(TokenKind::Newline)?;

        let module = self.import_path_stem(&raw, str_span)?;
        Ok(Stmt::Import {
            module,
            path: Some(raw),
            span,
        })
    }

    /// Validate a string import path and return the stem it binds. The rules keep
    /// paths portable and the binding name usable: forward slashes only, relative,
    /// ends in `.doge`, and a stem that is a legal identifier.
    fn import_path_stem(&self, raw: &str, span: Span) -> Result<String, Diagnostic> {
        let bad = |message: &str, hint: &str| {
            self.diag(span, message.to_string())
                .with_headline("very path. much confuse.")
                .with_hint(hint.to_string())
        };

        if raw.contains('\\') {
            return Err(bad(
                "an import path uses / separators, not \\",
                "write forward slashes — so \"lib/utils.doge\"",
            ));
        }
        if raw.starts_with('/') {
            return Err(bad(
                "an import path is relative to this file, so it cannot start with /",
                "drop the leading / — so \"lib/utils.doge\"",
            ));
        }
        let Some(file) = raw.rsplit('/').next().filter(|f| !f.is_empty()) else {
            return Err(bad(
                "an import path needs a file name",
                "point at a .doge file — so \"lib/utils.doge\"",
            ));
        };
        let Some(stem) = file.strip_suffix(".doge") else {
            return Err(bad(
                "an import path names a .doge file",
                "add the extension — so \"lib/utils.doge\"",
            ));
        };
        if stem.is_empty() || !is_ident(stem) {
            return Err(bad(
                "the file name in an import path must be a plain name (so it can bind the module)",
                "rename the file to a plain name — so \"lib/utils.doge\"",
            ));
        }
        Ok(stem.to_string())
    }

    /// `many NAME [much PARENT]: … wow` — an object definition whose body is only
    /// functions. The optional `much PARENT` names the class it inherits from.
    pub(super) fn parse_many(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::Many)?;
        let (name, _) = self.eat_ident("an object name after many")?;
        let parent = if self.is(&TokenKind::Much) {
            self.advance();
            let (parent, _) = self.eat_ident("a parent object name after much")?;
            Some(parent)
        } else {
            None
        };
        self.eat(TokenKind::Colon)?;
        let body = self.parse_block()?;
        let mut methods = Vec::new();
        for stmt in body {
            match stmt {
                Stmt::FuncDef { .. } => methods.push(stmt),
                other => {
                    let bad = other.span();
                    return Err(self
                        .diag(bad, "an object body may only hold methods (such …:)")
                        .with_headline("very object. much confuse.")
                        .with_hint("move this out of the object, or make it a method"));
                }
            }
        }
        if !self.is(&TokenKind::Wow) {
            return Err(self.missing_wow(self.current_span(), "object"));
        }
        self.advance(); // wow
        self.eat(TokenKind::Newline)?;
        Ok(Stmt::ObjDef {
            name,
            parent,
            methods,
            span,
        })
    }

    pub(super) fn parse_very(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::Very)?;
        let first = self.parse_expr()?;
        if self.is(&TokenKind::Comma) {
            return self.finish_multi_assign(first, true, span);
        }
        let op = match self.peek() {
            TokenKind::Eq => None,
            TokenKind::AugAssign(op) => Some(*op),
            _ => {
                return Err(self
                    .diag(
                        first.span(),
                        "very always reassigns — doge expects = after the target",
                    )
                    .with_hint("very age = 9"))
            }
        };
        self.advance();
        let expr = self.parse_assign_rhs(false)?;
        self.eat(TokenKind::Newline)?;
        self.require_target(&first)?;
        Ok(Stmt::Assign {
            targets: vec![first],
            rest: None,
            expr,
            op,
            flavored: true,
            span,
        })
    }

    pub(super) fn parse_pls(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::Pls)?;
        let body = self.parse_block()?;
        self.eat(TokenKind::OhNo)?;
        let (err_name, _) = self.eat_ident("the caught error's name after oh no")?;
        self.eat(TokenKind::Bang)?;
        let handler = self.parse_block()?;
        Ok(Stmt::Try {
            body,
            err_name,
            handler,
            span,
        })
    }

    pub(super) fn parse_if(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::If)?;
        let mut branches = Vec::new();
        let cond = self.parse_expr()?;
        self.eat(TokenKind::Colon)?;
        let body = self.parse_block()?;
        branches.push((cond, body));

        while self.is(&TokenKind::Elif) {
            self.advance();
            let cond = self.parse_expr()?;
            self.eat(TokenKind::Colon)?;
            let body = self.parse_block()?;
            branches.push((cond, body));
        }

        let else_body = if self.is(&TokenKind::Else) {
            self.advance();
            self.eat(TokenKind::Colon)?;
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
        let (first, _) = self.eat_ident("a loop variable after for")?;
        let (vars, rest) = if self.is(&TokenKind::Comma) {
            self.parse_target_names(first)?
        } else {
            (vec![first], None)
        };
        self.eat(TokenKind::In)?;
        let iter = self.parse_expr()?;
        self.eat(TokenKind::Colon)?;
        let body = self.parse_block()?;
        Ok(Stmt::For {
            vars,
            rest,
            iter,
            body,
            span,
        })
    }

    pub(super) fn parse_while(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::While)?;
        let cond = self.parse_expr()?;
        self.eat(TokenKind::Colon)?;
        let body = self.parse_block()?;
        Ok(Stmt::While { cond, body, span })
    }

    pub(super) fn parse_bark(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::Bark)?;
        let expr = self.parse_expr()?;
        self.eat(TokenKind::Newline)?;
        Ok(Stmt::Bark { expr, span })
    }

    pub(super) fn parse_bonk(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::Bonk)?;
        let expr = self.parse_expr()?;
        self.eat(TokenKind::Newline)?;
        Ok(Stmt::Bonk { expr, span })
    }

    /// `amaze cond` or `amaze cond, message` — assert. The optional message
    /// follows a comma; `parse_expr` stops at the comma, so the split is clean.
    pub(super) fn parse_amaze(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::Amaze)?;
        let cond = self.parse_expr()?;
        let message = if self.is(&TokenKind::Comma) {
            self.advance();
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.eat(TokenKind::Newline)?;
        Ok(Stmt::Amaze {
            cond,
            message,
            span,
        })
    }

    pub(super) fn parse_return(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        self.eat(TokenKind::Return)?;
        let expr = if self.is(&TokenKind::Newline) {
            None
        } else {
            Some(self.parse_expr()?)
        };
        self.eat(TokenKind::Newline)?;
        Ok(Stmt::Return { expr, span })
    }

    /// A leading expression: an assignment if `=` follows a valid target,
    /// otherwise a bare expression statement.
    pub(super) fn parse_expr_or_assign(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current_span();
        let expr = self.parse_expr()?;
        if self.is(&TokenKind::Comma) {
            return self.finish_multi_assign(expr, false, span);
        }
        // `Some(None)` is a plain `=`; `Some(Some(op))` is an augmented `op=`.
        let assign = match self.peek() {
            TokenKind::Eq => Some(None),
            TokenKind::AugAssign(op) => Some(Some(*op)),
            _ => None,
        };
        if let Some(op) = assign {
            self.advance();
            let value = self.parse_assign_rhs(false)?;
            self.eat(TokenKind::Newline)?;
            self.require_target(&expr)?;
            Ok(Stmt::Assign {
                targets: vec![expr],
                rest: None,
                expr: value,
                op,
                flavored: false,
                span,
            })
        } else {
            self.eat(TokenKind::Newline)?;
            Ok(Stmt::ExprStmt { expr })
        }
    }

    /// A block: `NEWLINE INDENT { statement } DEDENT` (docs/GRAMMAR.md).
    pub(super) fn parse_block(&mut self) -> Result<Vec<Stmt>, Diagnostic> {
        self.eat(TokenKind::Newline)?;
        self.eat(TokenKind::Indent).map_err(|_| {
            let span = self.current_span();
            self.diag(span, "doge expected an indented block here")
                .with_headline("very flat. much empty.")
                .with_hint("indent the body with spaces")
        })?;
        let mut stmts = Vec::new();
        while !self.is(&TokenKind::Dedent) {
            if self.is(&TokenKind::Eof) {
                // The lexer balances every Indent with a Dedent, so this only
                // fires on a genuinely truncated stream — treat it as end early.
                return Err(self.missing_wow(self.current_span(), "block"));
            }
            stmts.push(self.parse_statement()?);
        }
        self.eat(TokenKind::Dedent)?;
        Ok(stmts)
    }
}

/// Whether `s` is a legal Doge identifier: a leading letter or `_`, then letters,
/// digits, or `_`. Mirrors the lexer's word rule ([`crate::lexer`]) so an import
/// path's stem can only bind a name the lexer would accept.
fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
