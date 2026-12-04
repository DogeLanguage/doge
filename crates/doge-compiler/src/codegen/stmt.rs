use super::*;

impl Codegen {
    /// Emit one statement at indentation `level`.
    pub(super) fn stmt(&self, stmt: &Stmt, level: usize, emit: &mut Emit, out: &mut String) {
        let whole = stmt.error_span();
        match stmt {
            Stmt::ConstDecl {
                name, expr, slot, ..
            } => self.decl(Names::one(name, slot), expr, whole, level, emit, out),
            Stmt::Decl {
                names,
                rest,
                expr,
                slots,
                ..
            } => self.decl(
                Names::new(names, rest, slots, Bind::Declare),
                expr,
                whole,
                level,
                emit,
                out,
            ),
            Stmt::Assign {
                targets,
                rest,
                expr,
                op,
                ..
            } => match op {
                None => self.assign((targets, rest.as_ref()), expr, whole, level, emit, out),
                Some(op) => self.aug_assign(&targets[0], (*op, expr), whole, level, emit, out),
            },
            Stmt::Bark { expr, .. } => self.bark(expr, whole, level, emit, out),
            Stmt::If {
                branches,
                else_body,
                ..
            } => self.if_chain(branches, else_body.as_deref(), level, emit, out),
            Stmt::For {
                vars,
                rest,
                iter,
                body,
                slots,
                fresh,
                ..
            } => {
                let vars = Names::new(vars, rest, slots, Bind::Fresh);
                self.for_loop(vars, (iter, body, fresh), whole, level, emit, out)
            }
            Stmt::While {
                cond, body, fresh, ..
            } => self.while_loop(cond, (body, fresh), level, emit, out),
            Stmt::Try {
                body,
                err_name,
                handler,
                err_slot,
                ..
            } => self.try_block(body, (err_name, *err_slot), handler, level, emit, out),
            Stmt::Return { expr, .. } => self.return_stmt(expr.as_ref(), level, emit, out),
            Stmt::Bonk { expr, .. } => self.bonk(expr, whole, level, emit, out),
            Stmt::Amaze { cond, message, .. } => {
                self.amaze(cond, message.as_ref(), whole, level, emit, out)
            }
            Stmt::Bork { .. } => self.loop_jump("break", level, emit, out),
            Stmt::Continue { .. } => self.loop_jump("continue", level, emit, out),
            Stmt::ExprStmt { expr } => self.expr_stmt(expr, level, emit, out),
            Stmt::FuncDef {
                name, span, frame, ..
            } => self.nested_function((name, frame), *span, level, emit, out),
            Stmt::Import { .. } => {
                unreachable!("compiler bug: the checker rejects an import below the top level")
            }
            Stmt::ObjDef { .. } => {
                unreachable!("compiler bug: the checker rejects an object below the top level")
            }
        }
    }

    fn block(&self, body: &[Stmt], level: usize, emit: &mut Emit, out: &mut String) {
        for stmt in body {
            self.stmt(stmt, level + 1, emit, out);
        }
    }

    /// `such`/`so`: bind the value to each declared name.
    fn decl(
        &self,
        names: Names,
        expr: &Expr,
        whole: Span,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let value = self.expr(expr, emit);
        self.bind_names(names, &value, whole, level, emit, out);
    }

    fn bark(&self, expr: &Expr, whole: Span, level: usize, emit: &Emit, out: &mut String) {
        let pad = "    ".repeat(level);
        let call = format!("bark({})", self.operand(expr, emit, false));
        out.push_str(&format!("{pad}let _ = {};\n", self.fail(emit, call, whole)));
    }

    fn expr_stmt(&self, expr: &Expr, level: usize, emit: &Emit, out: &mut String) {
        let pad = "    ".repeat(level);
        out.push_str(&format!("{pad}let _ = {};\n", self.expr(expr, emit)));
    }

    fn if_chain(
        &self,
        branches: &[(Expr, Vec<Stmt>)],
        else_body: Option<&[Stmt]>,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        for (i, (cond, body)) in branches.iter().enumerate() {
            let head = if i == 0 { "if" } else { "} else if" };
            let cond = self.expr(cond, emit);
            out.push_str(&format!("{pad}{head} ({cond}).truthy() {{\n"));
            self.block(body, level, emit, out);
        }
        if let Some(body) = else_body {
            out.push_str(&format!("{pad}}} else {{\n"));
            self.block(body, level, emit, out);
        }
        out.push_str(&format!("{pad}}}\n"));
    }

    /// `head` is the `for … in …` line an unpacking failure underlines.
    fn for_loop(
        &self,
        vars: Names,
        (iter, body, fresh): (&Expr, &[Stmt], &[(String, Res)]),
        head: Span,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let iter_expr = self.expr(iter, emit);
        let iter_call = self.fail(emit, format!("iter_value({iter_expr})"), iter.span());
        let label = self.next_label(emit);
        out.push_str(&format!("{pad}'l{label}: for item in {iter_call} {{\n"));
        emit.loop_stack.push(label);
        renew(fresh, level + 1, out);
        self.bind_names(vars, "item", head, level + 1, emit, out);
        self.block(body, level, emit, out);
        emit.loop_stack.pop();
        out.push_str(&format!("{pad}}}\n"));
    }

    /// A labeled `loop` that tests the condition at the top of each pass.
    fn while_loop(
        &self,
        cond: &Expr,
        (body, fresh): (&[Stmt], &[(String, Res)]),
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let label = self.next_label(emit);
        out.push_str(&format!("{pad}'l{label}: loop {{\n"));
        emit.loop_stack.push(label);
        let inner = "    ".repeat(level + 1);
        out.push_str(&format!(
            "{inner}if !({}).truthy() {{ break 'l{label} }}\n",
            self.expr(cond, emit)
        ));
        renew(fresh, level + 1, out);
        self.block(body, level, emit, out);
        emit.loop_stack.pop();
        out.push_str(&format!("{pad}}}\n"));
    }

    /// `pls`/`oh no`: the body is a labeled block a failure breaks out of with
    /// its error, which the handler binds as an `Error` value.
    fn try_block(
        &self,
        body: &[Stmt],
        (err_name, err_slot): (&str, Res),
        handler: &[Stmt],
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let inner = "    ".repeat(level + 1);
        let label = self.next_label(emit);
        out.push_str(&format!(
            "{pad}let attempt{label}: DogeResult<()> = 'p{label}: {{\n"
        ));
        emit.try_stack.push(label);
        self.block(body, level, emit, out);
        emit.try_stack.pop();
        out.push_str(&format!("{inner}Ok(())\n"));
        out.push_str(&format!("{pad}}};\n"));
        out.push_str(&format!("{pad}if let Err(e) = attempt{label} {{\n"));
        out.push_str(&format!(
            "{inner}{}\n",
            self.emit_bind(
                emit,
                (err_name, err_slot, Bind::Fresh),
                "error_value(&e, FILES)"
            )
        ));
        self.block(handler, level, emit, out);
        out.push_str(&format!("{pad}}}\n"));
    }

    fn return_stmt(&self, expr: Option<&Expr>, level: usize, emit: &Emit, out: &mut String) {
        let pad = "    ".repeat(level);
        let value = match expr {
            Some(expr) => self.expr(expr, emit),
            None => "Value::None".to_string(),
        };
        out.push_str(&format!("{pad}return Ok({value});\n"));
    }

    fn bonk(&self, expr: &Expr, whole: Span, level: usize, emit: &Emit, out: &mut String) {
        let pad = "    ".repeat(level);
        let error = format!("bonk_error(&{})", self.expr(expr, emit));
        out.push_str(&format!("{pad}{};\n", self.raise(emit, &error, whole)));
    }

    /// `amaze`: the message is built inside the failure branch, so only a
    /// failing assertion evaluates it.
    fn amaze(
        &self,
        cond: &Expr,
        message: Option<&Expr>,
        whole: Span,
        level: usize,
        emit: &Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let cond = self.expr(cond, emit);
        let message = match message {
            Some(message) => format!("Some(&{})", self.expr(message, emit)),
            None => "None".to_string(),
        };
        let raise = self.raise(emit, &format!("assert_error({message})"), whole);
        out.push_str(&format!("{pad}if !({cond}).truthy() {{ {raise}; }}\n"));
    }

    /// `bork` (`break`) or `continue`, aimed at the innermost loop's label.
    fn loop_jump(&self, jump: &str, level: usize, emit: &Emit, out: &mut String) {
        let pad = "    ".repeat(level);
        let label = emit
            .loop_stack
            .last()
            .expect("compiler bug: the checker rejects bork or continue outside a loop");
        out.push_str(&format!("{pad}{jump} 'l{label};\n"));
    }

    /// A nested `such name:` binds its name to a function value carrying the
    /// cells it captured.
    fn nested_function(
        &self,
        (name, frame): (&str, &FrameLayout),
        span: Span,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let id = emit
            .analysis
            .fn_info
            .get(&(emit.file_id, span))
            .and_then(|i| i.fn_id)
            .expect("compiler bug: nested function without an id");
        emit.materialized.borrow_mut().insert(id);
        let caps: Vec<String> = frame
            .captures
            .iter()
            .map(|(c, at)| match at {
                Res::GlobalCell(_) => {
                    let field = field_name(emit.file_id, c);
                    let read = format!("global_cell(&env.{field}, \"{}\")", escape_str(c));
                    self.fail(emit, read, span)
                }
                _ => format!("{NAME_PREFIX}{c}.clone()"),
            })
            .collect();
        let value = format!(
            "Value::function({id}u32, \"{}\", vec![{}])",
            escape_str(name),
            caps.join(", ")
        );
        out.push_str(&format!(
            "{pad}{}\n",
            self.emit_bind(emit, (name, frame.binds, Bind::Declare), &value)
        ));
    }

    /// The next number from the per-file counter that names labels and
    /// temporaries.
    pub(super) fn next_label(&self, emit: &mut Emit) -> u32 {
        let label = emit.counter;
        emit.counter += 1;
        label
    }

    /// Leave with the `DogeError` expression `error`, raised at `span`: a break
    /// to the innermost `pls` label inside a try body, a `return` otherwise.
    fn raise(&self, emit: &Emit, error: &str, span: Span) -> String {
        let error = match self.site(emit, span) {
            Some(site) => format!("{error}.at(SITES[{site}].clone())"),
            None => error.to_string(),
        };
        match emit.try_stack.last() {
            Some(label) => format!("break 'p{label} Err({error})"),
            None => format!("return Err({error})"),
        }
    }

    /// Wrap a fallible runtime call so a failure is located at `span` and
    /// propagates correctly: a plain `?` at the function level, or a break to the
    /// innermost `pls` label when inside a try body (so `oh no` can catch it
    /// instead of unwinding the call).
    pub(super) fn fail(&self, emit: &Emit, call: String, span: Span) -> String {
        let call = match self.site(emit, span) {
            Some(site) => format!("{call}.at(&SITES[{site}])"),
            None => call,
        };
        match emit.try_stack.last() {
            Some(label) => {
                format!("(match {call} {{ Ok(v) => v, Err(e) => break 'p{label} Err(e) }})")
            }
            None => format!("{call}?"),
        }
    }

    /// The `SITES` index a failure at `span` reports, as `emit.site_mode` says:
    /// `None` when the caller supplies the site.
    fn site(&self, emit: &Emit, span: Span) -> Option<usize> {
        let span = match emit.site_mode.get() {
            SiteMode::Own => span,
            SiteMode::Call(call) => call,
            SiteMode::Unsited => return None,
        };
        let entry = format!(
            "site({}, {}, {}, {}, {}, \"{}\")",
            emit.file_id,
            span.line,
            span.col,
            span.end_line,
            span.end_col,
            escape_str(&emit.func_label)
        );
        Some(emit.sites.borrow_mut().intern(entry))
    }
}

/// Give each cell a loop body declares a new one at the start of a pass, so a
/// closure made in an earlier pass keeps its own.
fn renew(fresh: &[(String, Res)], level: usize, out: &mut String) {
    let pad = "    ".repeat(level);
    for (name, _) in fresh {
        out.push_str(&format!(
            "{pad}{NAME_PREFIX}{name} = new_cell(Value::None);\n"
        ));
    }
}
