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
                    .check_expr(expr, ctx)
                    .and_then(|()| self.check_distinct_targets(names, rest.as_deref(), *span));
                self.report(result);
                ctx.locals.extend(names.iter().cloned());
                ctx.locals.extend(rest.iter().cloned());
            }
            Stmt::ConstDecl { name, expr, .. } => {
                let result = self.check_expr(expr, ctx);
                self.report(result);
                ctx.locals.insert(name.clone());
                self.consts.insert(name.clone());
            }
            Stmt::Import { module, .. } => {
                ctx.locals.insert(module.clone());
            }
            Stmt::Assign {
                targets,
                rest,
                expr,
                span,
                ..
            } => {
                let result = self.check_expr(expr, ctx).and_then(|()| {
                    targets
                        .iter()
                        .chain(rest)
                        .try_for_each(|target| self.check_assign_target(target, ctx, *span))
                });
                self.report(result);
            }
            Stmt::Bark { expr, .. } | Stmt::Bonk { expr, .. } => {
                let result = self.check_expr(expr, ctx);
                self.report(result);
            }
            Stmt::If {
                branches,
                else_body,
                ..
            } => {
                for (cond, body) in branches {
                    let result = self.check_expr(cond, ctx);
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
                    .check_expr(iter, ctx)
                    .and_then(|()| self.check_distinct_targets(vars, rest.as_deref(), *span));
                self.report(result);
                ctx.locals.extend(vars.iter().cloned());
                ctx.locals.extend(rest.iter().cloned());
                ctx.loop_depth += 1;
                self.check_stmts(body, ctx);
                ctx.loop_depth -= 1;
            }
            Stmt::While { cond, body, .. } => {
                let result = self.check_expr(cond, ctx);
                self.report(result);
                ctx.loop_depth += 1;
                self.check_stmts(body, ctx);
                ctx.loop_depth -= 1;
            }
            Stmt::FuncDef {
                name,
                params,
                body,
                span,
            } => {
                ctx.locals.insert(name.clone());
                // A nested function sees the enclosing function's locals; a
                // top-level function only sees globals (added inside check_function).
                let enclosing = if ctx.in_function {
                    ctx.locals.clone()
                } else {
                    HashSet::new()
                };
                let mut owners = ctx.owners.clone();
                owners.push(*span);
                self.check_function(params, body, false, &enclosing, owners);
            }
            Stmt::ObjDef { name, methods, .. } => {
                ctx.locals.insert(name.clone());
                for method in methods {
                    if let Stmt::FuncDef {
                        params, body, span, ..
                    } = method
                    {
                        self.check_function(params, body, true, &HashSet::new(), vec![*span]);
                    }
                }
            }
            Stmt::Try {
                body,
                err_name,
                handler,
                ..
            } => {
                self.check_stmts(body, ctx);
                ctx.locals.insert(err_name.clone());
                self.check_stmts(handler, ctx);
            }
            Stmt::Return { expr, span } => {
                let result = if ctx.in_function {
                    expr.as_ref()
                        .map_or(Ok(()), |expr| self.check_expr(expr, ctx))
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
                let result = self.check_expr(cond, ctx).and_then(|()| {
                    message
                        .as_ref()
                        .map_or(Ok(()), |message| self.check_expr(message, ctx))
                });
                self.report(result);
            }
            Stmt::Bork { span } => {
                if ctx.loop_depth == 0 {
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
                if ctx.loop_depth == 0 {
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
                    .foreign_statement(expr, ctx)
                    .and_then(|()| self.check_expr(expr, ctx));
                self.report(result);
            }
        }
    }

    /// Every top-level definition (function, object, or import) introduces a
    /// name that must be unique: not a builtin, not another definition, and not a
    /// hoisted variable/loop/error name. Within an object, method names must be
    /// unique too.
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
            if crate::builtins::is_builtin(name) {
                found.push(self.name_clash(span, format!("{name} is already a builtin"), None));
            } else if seen.contains_key(name) || hoisted.contains(name) {
                let message = format!("{name} is already defined");
                let first = seen
                    .get(name)
                    .copied()
                    .or_else(|| self.declared.first_variable(name));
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
        self.diags.extend(found);
    }

    /// Check a function or method body. Its scope starts from the enclosing
    /// function's locals (empty for a top-level function or method, which only
    /// see globals), plus `self` for a method, its parameters, and every
    /// nested-function name it defines, the last so siblings can call each other
    /// regardless of order.
    pub(super) fn check_function(
        &mut self,
        params: &Params,
        body: &[Stmt],
        is_method: bool,
        enclosing: &HashSet<String>,
        owners: Vec<Span>,
    ) {
        self.check_duplicate_params(params);
        let binding = params.binding_names();
        self.check_scope_collisions(&binding, body);

        let mut locals = enclosing.clone();
        if is_method {
            locals.insert("self".to_string());
        }
        for param in &binding {
            locals.insert(param.clone());
        }
        for name in nested_func_names(body) {
            locals.insert(name);
        }
        let mut ctx = Ctx {
            locals,
            in_function: true,
            loop_depth: 0,
            owners,
        };
        self.check_stmts(body, &mut ctx);
    }

    /// Every parameter name in a header, including the trailing `many rest`, is
    /// distinct. A repeat would silently shadow the earlier binding.
    pub(super) fn check_duplicate_params(&mut self, params: &Params) {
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
        self.diags.extend(found);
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
            if crate::builtins::is_builtin(name) {
                found.push(self.name_clash(span, format!("{name} is already a builtin"), None));
                continue;
            }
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

    /// Verify an assignment target: the name must already be declared, and must
    /// not be a constant. Index/attr targets only require their object to be in
    /// scope (checked as an ordinary read).
    pub(super) fn check_assign_target(
        &self,
        target: &Expr,
        ctx: &Ctx,
        span: Span,
    ) -> Result<(), Diagnostic> {
        match target {
            Expr::Ident { name, .. } => {
                if self.consts.contains(name) {
                    return Err(self
                        .diag(
                            codes::CONST_REASSIGN,
                            span,
                            format!("cannot reassign so {name}: it is a constant"),
                        )
                        .with_hint(format!("pick a new name, or declare {name} with such")));
                }
                if !self.in_scope(name, ctx) {
                    return Err(self.undeclared_assign(name, span, ctx));
                }
                Ok(())
            }
            // `xs[0] = …` / `x.name = …`: the object is read, so check it.
            Expr::Index { .. } | Expr::Attr { .. } => self.check_expr(target, ctx),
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

    pub(super) fn check_expr(&self, expr: &Expr, ctx: &Ctx) -> Result<(), Diagnostic> {
        match expr {
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Str { .. }
            | Expr::Bool { .. }
            | Expr::None { .. } => Ok(()),
            Expr::Ident { name, span } => {
                if self.in_scope(name, ctx) {
                    Ok(())
                } else {
                    Err(self.unknown_name(name, *span, ctx))
                }
            }
            Expr::List { items, .. } | Expr::Set { items, .. } => {
                for item in items {
                    self.check_expr(item, ctx)?;
                }
                Ok(())
            }
            Expr::Dict { entries, .. } => {
                for (key, value) in entries {
                    self.check_expr(key, ctx)?;
                    self.check_expr(value, ctx)?;
                }
                Ok(())
            }
            Expr::Binary { lhs, rhs, .. } => {
                self.check_expr(lhs, ctx)?;
                self.check_expr(rhs, ctx)
            }
            Expr::Unary { operand, .. } => self.check_expr(operand, ctx),
            Expr::Call {
                callee,
                args,
                kwargs,
                ..
            } => {
                self.check_expr(callee, ctx)?;
                for arg in args {
                    self.check_expr(arg, ctx)?;
                }
                for (_, value) in kwargs {
                    self.check_expr(value, ctx)?;
                }
                Ok(())
            }
            Expr::Index { obj, index, .. } => {
                self.check_expr(obj, ctx)?;
                self.check_expr(index, ctx)
            }
            Expr::Slice {
                obj,
                start,
                end,
                step,
                ..
            } => {
                self.check_expr(obj, ctx)?;
                for part in [start, end, step].into_iter().flatten() {
                    self.check_expr(part, ctx)?;
                }
                Ok(())
            }
            Expr::Ternary {
                cond,
                then,
                otherwise,
                ..
            } => {
                self.check_expr(cond, ctx)?;
                self.check_expr(then, ctx)?;
                self.check_expr(otherwise, ctx)
            }
            // Attribute names are dynamic; only the object is a name to resolve.
            Expr::Attr { obj, .. } => self.check_expr(obj, ctx),
            Expr::SuperCall { args, .. } => {
                for arg in args {
                    self.check_expr(arg, ctx)?;
                }
                Ok(())
            }
            Expr::StrInterp { parts, .. } => {
                for part in parts {
                    if let InterpPart::Expr(hole) = part {
                        self.check_expr(hole, ctx)?;
                    }
                }
                Ok(())
            }
        }
    }
}
