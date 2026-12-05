use super::scopes::*;
use super::*;

impl Checker<'_> {
    pub(super) fn check_stmts(&mut self, stmts: &[Stmt], ctx: &mut Ctx) {
        for stmt in stmts {
            self.check_stmt(stmt, ctx);
        }
    }

    /// Check one statement, keeping its first error and going on: a block's
    /// statements are checked even when its header had an error, and every name
    /// a statement binds is bound either way, so one mistake is reported once.
    pub(super) fn check_stmt(&mut self, stmt: &Stmt, ctx: &mut Ctx) {
        match stmt {
            Stmt::Decl {
                names,
                rest,
                expr,
                span,
                ..
            } => {
                let result = self
                    .check_expr(expr)
                    .and_then(|()| self.check_distinct_targets(names, rest.as_deref(), *span));
                self.report(result);
            }
            Stmt::ConstDecl { expr, .. } => {
                let result = self.check_expr(expr);
                self.report(result);
            }
            Stmt::Import { .. } => {}
            Stmt::Assign {
                targets,
                rest,
                expr,
                span,
                ..
            } => {
                let result = self.check_expr(expr).and_then(|()| {
                    targets
                        .iter()
                        .chain(rest)
                        .try_for_each(|target| self.check_assign_target(target, *span))
                });
                self.report(result);
            }
            Stmt::Bark { expr, .. } | Stmt::Bonk { expr, .. } => {
                let result = self.check_expr(expr);
                self.report(result);
            }
            Stmt::If {
                branches,
                else_body,
                ..
            } => {
                for (cond, body) in branches {
                    let result = self.check_expr(cond);
                    self.report(result);
                    self.check_stmts(body, ctx);
                }
                if let Some(body) = else_body {
                    self.check_stmts(body, ctx);
                }
            }
            Stmt::For {
                vars,
                rest,
                iter,
                body,
                span,
                ..
            } => {
                let result = self
                    .check_expr(iter)
                    .and_then(|()| self.check_distinct_targets(vars, rest.as_deref(), *span));
                self.report(result);
                ctx.loop_depth += 1;
                self.check_stmts(body, ctx);
                ctx.loop_depth -= 1;
            }
            Stmt::While { cond, body, .. } => {
                let result = self.check_expr(cond);
                self.report(result);
                ctx.loop_depth += 1;
                self.check_stmts(body, ctx);
                ctx.loop_depth -= 1;
            }
            Stmt::FuncDef { params, body, .. } => self.check_function(params, body),
            Stmt::ObjDef { methods, .. } => {
                for method in methods {
                    if let Stmt::FuncDef { params, body, .. } = method {
                        self.check_function(params, body);
                    }
                }
            }
            Stmt::Try {
                body,
                catch,
                cleanup,
                ..
            } => {
                self.check_stmts(body, ctx);
                if let Some(catch) = catch {
                    self.check_stmts(&catch.body, ctx);
                }
                if let Some(cleanup) = cleanup {
                    let outer = ctx.cleanup_depth.replace(ctx.loop_depth);
                    self.check_stmts(cleanup, ctx);
                    ctx.cleanup_depth = outer;
                }
            }
            Stmt::Return { expr, span } => {
                let result = if ctx.in_function && ctx.cleanup_depth.is_some() {
                    Err(self.cleanup_escape(*span, "return"))
                } else if ctx.in_function {
                    expr.as_ref().map_or(Ok(()), |expr| self.check_expr(expr))
                } else {
                    Err(self
                        .diag(
                            codes::RETURN_OUTSIDE_FUNCTION,
                            *span,
                            "return only makes sense inside a function",
                        )
                        .with_hint("put this return inside a such …: function"))
                };
                self.report(result);
            }
            Stmt::Amaze { cond, message, .. } => {
                let result = self.check_expr(cond).and_then(|()| {
                    message
                        .as_ref()
                        .map_or(Ok(()), |message| self.check_expr(message))
                });
                self.report(result);
            }
            Stmt::Bork { span } => {
                if ctx.leaves_cleanup() {
                    let diag = self.cleanup_escape(*span, "bork");
                    self.diags.push(diag);
                } else if ctx.loop_depth == 0 {
                    let diag = self
                        .diag(
                            codes::BORK_OUTSIDE_LOOP,
                            *span,
                            "bork can only break out of a loop",
                        )
                        .with_hint("use bork inside a for or while loop");
                    self.diags.push(diag);
                }
            }
            Stmt::Continue { span } => {
                if ctx.leaves_cleanup() {
                    let diag = self.cleanup_escape(*span, "continue");
                    self.diags.push(diag);
                } else if ctx.loop_depth == 0 {
                    let diag = self
                        .diag(
                            codes::CONTINUE_OUTSIDE_LOOP,
                            *span,
                            "continue can only skip within a loop",
                        )
                        .with_hint("use continue inside a for or while loop");
                    self.diags.push(diag);
                }
            }
            Stmt::ExprStmt { expr } => {
                let result = self
                    .foreign_statement(expr)
                    .and_then(|()| self.check_expr(expr));
                self.report(result);
            }
        }
    }

    /// `jump` (`return`, `bork`, or `continue`) would leave an `anyway` block,
    /// dropping the error or value still pending from its `pls`.
    fn cleanup_escape(&self, span: Span, jump: &str) -> Diagnostic {
        let pending = if jump == "return" {
            "an error or return value"
        } else {
            "an error"
        };
        self.diag(
            codes::ANYWAY_ESCAPE,
            span,
            format!("{jump} inside anyway would throw away {pending} that may still be pending"),
        )
        .with_hint(format!("move the {jump} after the pls block"))
    }

    /// Every top-level definition (function, object, or import) introduces a
    /// name that must be unique: not another definition, and not a hoisted
    /// variable/loop/error name. Within an object, method names must be unique
    /// too.
    pub(super) fn check_unique_toplevel(&mut self, script: &Script) {
        let hoisted = crate::ast::toplevel_hoisted(&script.stmts);
        let hoisted: HashSet<&str> = hoisted.iter().map(String::as_str).collect();
        let mut found = Vec::new();

        let mut seen: HashMap<&str, Span> = HashMap::new();
        for stmt in &script.stmts {
            let (name, span) = match stmt {
                Stmt::FuncDef { name, span, .. } | Stmt::ObjDef { name, span, .. } => {
                    (name.as_str(), *span)
                }
                Stmt::Import { module, span, .. } => (module.as_str(), *span),
                _ => continue,
            };
            if BUILTIN_CLASSES.contains(&name) {
                found.push(self.builtin_class_clash(name, span));
            } else if seen.contains_key(name) || hoisted.contains(name) {
                let message = format!("{name} is already defined");
                let first = seen
                    .get(name)
                    .copied()
                    .or_else(|| unknown::first_variable(self.names, name));
                found.push(self.name_clash(span, message, first));
            } else {
                seen.insert(name, span);
            }

            if let Stmt::ObjDef {
                name: class,
                methods,
                ..
            } = stmt
            {
                let mut method_seen: HashMap<&str, Span> = HashMap::new();
                for method in methods {
                    if let Stmt::FuncDef {
                        name: method_name,
                        span: method_span,
                        ..
                    } = method
                    {
                        if let Some(&first) = method_seen.get(method_name.as_str()) {
                            found.push(self.method_clash(
                                *method_span,
                                format!("{class} already has a method {method_name}"),
                                first,
                            ));
                        } else {
                            method_seen.insert(method_name, *method_span);
                        }
                    }
                }
            }
        }
        let mut taken: Vec<&str> = BUILTIN_CLASSES
            .into_iter()
            .filter(|name| hoisted.contains(name))
            .collect();
        taken.sort_unstable();
        for name in taken {
            if let Some(span) = unknown::first_variable(self.names, name) {
                found.push(self.builtin_class_clash(name, span));
            }
        }
        self.diags.extend(found);
    }

    /// A top-level definition or variable takes the name of a built-in class.
    fn builtin_class_clash(&self, name: &str, span: Span) -> Diagnostic {
        self.diag(
            codes::DUPLICATE_NAME,
            span,
            format!("{name} is already a built-in class"),
        )
        .with_hint("pick a different name")
    }

    /// Check a function or method body: its header, its nested functions' names,
    /// and its statements.
    pub(super) fn check_function(&mut self, params: &Params, body: &[Stmt]) {
        self.check_duplicate_params(params);
        self.check_scope_collisions(&params.binding_names(), body);
        let mut ctx = Ctx {
            in_function: true,
            loop_depth: 0,
            cleanup_depth: None,
        };
        self.check_stmts(body, &mut ctx);
    }

    /// Every parameter name in a header, including the trailing `many rest`, is
    /// distinct. A repeat would silently shadow the earlier binding.
    pub(super) fn check_duplicate_params(&mut self, params: &Params) {
        let found = self.param_clashes(params);
        self.diags.extend(found);
    }

    fn param_clashes(&self, params: &Params) -> Vec<Diagnostic> {
        let mut seen: HashMap<&str, Span> = HashMap::new();
        let mut found = Vec::new();
        for param in &params.params {
            match seen.get(param.name.as_str()) {
                Some(&first) => {
                    let message = format!("parameter {} is named twice", param.name);
                    found.push(self.name_clash(param.span, message, Some(first)));
                }
                None => {
                    seen.insert(&param.name, param.span);
                }
            }
        }
        if let Some(rest) = &params.vararg {
            // A duplicate variadic name implies at least one earlier parameter, so
            // there is always a span to anchor the diagnostic to.
            if let Some(last) = params.params.last() {
                if let Some(&first) = seen.get(rest.as_str()) {
                    let message = format!("parameter {rest} is named twice");
                    found.push(self.name_clash(last.span, message, Some(first)));
                }
            }
        }
        found
    }

    /// A nested-function name is a fixed binding: it may not repeat, clash with a
    /// parameter, or clash with a variable/loop/error name in the same body.
    pub(super) fn check_scope_collisions(&mut self, params: &[String], body: &[Stmt]) {
        let mut others: HashMap<String, Option<Span>> =
            params.iter().map(|name| (name.clone(), None)).collect();
        collect_var_bindings(body, &mut others);
        let mut seen: HashMap<&str, Span> = HashMap::new();
        let mut found = Vec::new();
        for (name, span) in nested_funcs_with_span(body) {
            let first = match seen.get(name) {
                Some(&first) => Some(Some(first)),
                None => {
                    seen.insert(name, span);
                    others.get(name).copied()
                }
            };
            if let Some(first) = first {
                found.push(self.name_clash(span, format!("{name} is already defined"), first));
            }
        }
        self.diags.extend(found);
    }

    /// Verify an assignment target: the name must already be declared (whether
    /// it is a constant is [`super::flow`]'s). An item or field target only reads
    /// its object.
    pub(super) fn check_assign_target(&self, target: &Expr, span: Span) -> Result<(), Diagnostic> {
        match target {
            Expr::Ident { name, span: at, .. } => match self.unknown_at(*at) {
                Some(unknown) => Err(self.undeclared_assign(name, span, unknown)),
                None => Ok(()),
            },
            Expr::Index { .. } | Expr::Attr { .. } => self.check_expr(target),
            // The parser already guaranteed a valid target shape.
            _ => Ok(()),
        }
    }

    /// Every binding name in one destructuring `such`/`for` header, including the
    /// trailing `many` collector, is distinct. A repeat like `such a, a = …` would
    /// silently overwrite the first binding.
    pub(super) fn check_distinct_targets(
        &self,
        names: &[String],
        rest: Option<&str>,
        span: Span,
    ) -> Result<(), Diagnostic> {
        let mut seen: HashSet<&str> = HashSet::new();
        for name in names.iter().map(String::as_str).chain(rest) {
            if !seen.insert(name) {
                return Err(self.name_clash(span, format!("{name} is named twice"), None));
            }
        }
        Ok(())
    }

    /// The first name in `expr`, in evaluation order, the resolver found
    /// undeclared where it is used, or a lambda's or comprehension's names that
    /// clash.
    pub(super) fn check_expr(&self, expr: &Expr) -> Result<(), Diagnostic> {
        match expr {
            Expr::Ident { name, span, .. } => {
                if let Some(unknown) = self.unknown_at(*span) {
                    return Err(self.unknown_name(name, *span, unknown));
                }
            }
            Expr::Lambda { params, .. } => {
                if let Some(clash) = self.param_clashes(params).into_iter().next() {
                    return Err(clash);
                }
            }
            Expr::Comprehension { clauses, .. } => {
                for clause in clauses {
                    if let CompClause::For(head) = clause {
                        self.check_distinct_targets(&head.vars, head.rest.as_deref(), head.span)?;
                    }
                }
            }
            _ => {}
        }
        crate::ast::child_exprs(expr)
            .into_iter()
            .try_for_each(|child| self.check_expr(child))
    }
}
