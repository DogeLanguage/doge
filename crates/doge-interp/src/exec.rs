use doge_compiler as dc;
use doge_runtime::{
    add, add_assign, assert_error, bonk_error, error_value, index_set, iter_value, unpack_value,
    DogeResult, Value,
};

use crate::{cell, Ctx, Flow, Interp, Scope};

impl Interp {
    pub(crate) fn exec_stmts(&mut self, stmts: &[dc::Stmt], cx: Ctx) -> DogeResult<Flow> {
        for stmt in stmts {
            match self.exec_stmt(stmt, cx)? {
                Flow::Normal => {}
                escaped => return Ok(escaped),
            }
        }
        Ok(Flow::Normal)
    }

    /// Every arm that holds values across a nested evaluation is its own
    /// function, so the frame each nested block repeats stays small.
    pub(crate) fn exec_stmt(&mut self, stmt: &dc::Stmt, cx: Ctx) -> DogeResult<Flow> {
        let whole = stmt;
        match stmt {
            dc::Stmt::Decl {
                names, rest, expr, ..
            } => self.exec_decl((names, rest.as_deref()), expr, whole, cx),
            dc::Stmt::ConstDecl { name, expr, .. } => self.exec_const(name, expr, cx),
            // Imports are resolved during integration; nothing to run.
            dc::Stmt::Import { .. } => Ok(Flow::Normal),
            dc::Stmt::Assign {
                targets,
                rest,
                expr,
                op,
                ..
            } => {
                self.exec_assign(targets, rest.as_ref(), (expr, *op), whole, cx)?;
                Ok(Flow::Normal)
            }
            dc::Stmt::Bark { expr, .. } => self.exec_bark(expr, whole, cx),
            dc::Stmt::If {
                branches,
                else_body,
                ..
            } => self.exec_if(branches, else_body.as_deref(), cx),
            dc::Stmt::For {
                vars,
                rest,
                iter,
                body,
                ..
            } => self.exec_for((vars, rest.as_deref()), iter, body, whole, cx),
            dc::Stmt::While { cond, body, .. } => self.exec_while(cond, body, cx),
            dc::Stmt::FuncDef { name, .. } => {
                let value = self.make_function(name, cx);
                self.bind_name(cx.frame, name, value);
                Ok(Flow::Normal)
            }
            // Registered during analysis; the compiler supports only top-level objects.
            dc::Stmt::ObjDef { .. } => Ok(Flow::Normal),
            dc::Stmt::Try {
                body,
                err_name,
                handler,
                ..
            } => self.exec_try(body, err_name, handler, cx),
            dc::Stmt::Return { expr, .. } => self.exec_return(expr.as_ref(), cx),
            dc::Stmt::Bonk { expr, .. } => self.exec_bonk(expr, whole, cx),
            dc::Stmt::Amaze { cond, message, .. } => {
                self.exec_amaze(cond, message.as_ref(), whole, cx)
            }
            dc::Stmt::Bork { .. } => Ok(Flow::Break),
            dc::Stmt::Continue { .. } => Ok(Flow::Continue),
            dc::Stmt::ExprStmt { expr } => {
                self.eval(expr, cx)?;
                Ok(Flow::Normal)
            }
        }
    }

    #[inline(never)]
    fn exec_decl(
        &mut self,
        (names, rest): (&[String], Option<&str>),
        expr: &dc::Expr,
        whole: &dc::Stmt,
        cx: Ctx,
    ) -> DogeResult<Flow> {
        let value = self.eval(expr, cx)?;
        let bound = self.bind_destructure(names, rest, value, cx);
        self.at_stmt(bound, cx, whole)?;
        Ok(Flow::Normal)
    }

    #[inline(never)]
    fn exec_const(&mut self, name: &str, expr: &dc::Expr, cx: Ctx) -> DogeResult<Flow> {
        let value = self.eval(expr, cx)?;
        self.bind_name(cx.frame, name, value);
        Ok(Flow::Normal)
    }

    #[inline(never)]
    fn exec_bark(&mut self, expr: &dc::Expr, whole: &dc::Stmt, cx: Ctx) -> DogeResult<Flow> {
        let value = self.eval(expr, cx)?;
        self.at_stmt(doge_runtime::bark(&value), cx, whole)?;
        Ok(Flow::Normal)
    }

    fn exec_if(
        &mut self,
        branches: &[(dc::Expr, Vec<dc::Stmt>)],
        else_body: Option<&[dc::Stmt]>,
        cx: Ctx,
    ) -> DogeResult<Flow> {
        for (cond, body) in branches {
            if self.eval(cond, cx)?.truthy() {
                return self.exec_stmts(body, cx);
            }
        }
        match else_body {
            Some(body) => self.exec_stmts(body, cx),
            None => Ok(Flow::Normal),
        }
    }

    #[inline(never)]
    fn exec_while(&mut self, cond: &dc::Expr, body: &[dc::Stmt], cx: Ctx) -> DogeResult<Flow> {
        loop {
            self.at(doge_runtime::check_interrupt(), cx, cond.span())?;
            if !self.eval(cond, cx)?.truthy() {
                break;
            }
            match self.exec_stmts(body, cx)? {
                Flow::Normal | Flow::Continue => {}
                Flow::Break => break,
                ret @ Flow::Return(_) => return Ok(ret),
            }
        }
        Ok(Flow::Normal)
    }

    #[inline(never)]
    fn exec_try(
        &mut self,
        body: &[dc::Stmt],
        err_name: &str,
        handler: &[dc::Stmt],
        cx: Ctx,
    ) -> DogeResult<Flow> {
        match self.exec_stmts(body, cx) {
            Ok(flow) => Ok(flow),
            Err(err) if doge_runtime::interrupted() => Err(err),
            Err(err) => {
                let value = error_value(&err, &self.sources);
                self.bind_name(cx.frame, err_name, value);
                self.exec_stmts(handler, cx)
            }
        }
    }

    fn exec_return(&mut self, expr: Option<&dc::Expr>, cx: Ctx) -> DogeResult<Flow> {
        let value = match expr {
            Some(expr) => self.eval(expr, cx)?,
            None => Value::None,
        };
        Ok(Flow::Return(value))
    }

    #[inline(never)]
    fn exec_bonk(&mut self, expr: &dc::Expr, whole: &dc::Stmt, cx: Ctx) -> DogeResult<Flow> {
        let value = self.eval(expr, cx)?;
        Err(self.locate(bonk_error(&value), cx, whole.error_span()))
    }

    #[inline(never)]
    fn exec_amaze(
        &mut self,
        cond: &dc::Expr,
        message: Option<&dc::Expr>,
        whole: &dc::Stmt,
        cx: Ctx,
    ) -> DogeResult<Flow> {
        if self.eval(cond, cx)?.truthy() {
            return Ok(Flow::Normal);
        }
        // The message is evaluated only on failure, mirroring the compiler.
        let message = match message {
            Some(message) => Some(self.eval(message, cx)?),
            None => None,
        };
        Err(self.locate(assert_error(message.as_ref()), cx, whole.error_span()))
    }

    /// `head` is the `for … in …` line an unpacking failure underlines.
    #[inline(never)]
    fn exec_for(
        &mut self,
        (vars, rest): (&[String], Option<&str>),
        iter: &dc::Expr,
        body: &[dc::Stmt],
        head: &dc::Stmt,
        cx: Ctx,
    ) -> DogeResult<Flow> {
        let iterable = self.eval(iter, cx)?;
        for item in self.at(iter_value(iterable), cx, iter.span())? {
            self.at_stmt(doge_runtime::check_interrupt(), cx, head)?;
            let bound = self.bind_destructure(vars, rest, item, cx);
            self.at_stmt(bound, cx, head)?;
            match self.exec_stmts(body, cx)? {
                Flow::Normal | Flow::Continue => {}
                Flow::Break => break,
                ret @ Flow::Return(_) => return Ok(ret),
            }
        }
        Ok(Flow::Normal)
    }

    fn bind_destructure(
        &mut self,
        names: &[String],
        rest: Option<&str>,
        value: Value,
        cx: Ctx,
    ) -> DogeResult<()> {
        if names.len() == 1 && rest.is_none() {
            self.bind_name(cx.frame, &names[0], value);
            return Ok(());
        }
        let mut values = unpack_value(value, names.len(), rest.is_some())?;
        if let Some(rest) = rest {
            let collector = values
                .pop()
                .expect("compiler bug: unpack_value with a rest target returns the rest list last");
            self.bind_name(cx.frame, rest, collector);
        }
        for (name, value) in names.iter().zip(values) {
            self.bind_name(cx.frame, name, value);
        }
        Ok(())
    }

    /// `whole` is the statement, where an unpacking or operator failure is
    /// located; storing into an item or field fails at its target.
    #[inline(never)]
    fn exec_assign(
        &mut self,
        targets: &[dc::Expr],
        rest: Option<&dc::Expr>,
        (expr, op): (&dc::Expr, Option<dc::BinOp>),
        whole: &dc::Stmt,
        cx: Ctx,
    ) -> DogeResult<()> {
        if let Some(op) = op {
            // Augmented assignment is single-target (parser-guaranteed).
            return self.exec_augmented(&targets[0], (op, expr), whole, cx);
        }
        if let ([target], None) = (targets, rest) {
            if let Some((name, tail)) = dc::self_append(target, expr) {
                let old = self.read_name(cx, name)?;
                let tail = self.eval(tail, cx)?;
                let appended = self.append_to(cx, name, old, &tail);
                return self.at_stmt(appended, cx, whole);
            }
        }
        let value = self.eval(expr, cx)?;
        if targets.len() == 1 && rest.is_none() {
            return self.assign_target(&targets[0], value, cx);
        }
        let unpacked = unpack_value(value, targets.len(), rest.is_some());
        let mut values = self.at_stmt(unpacked, cx, whole)?;
        if let Some(rest) = rest {
            let collector = values
                .pop()
                .expect("compiler bug: unpack_value with a rest target returns the rest list last");
            self.assign_target(rest, collector, cx)?;
        }
        for (target, value) in targets.iter().zip(values) {
            self.assign_target(target, value, cx)?;
        }
        Ok(())
    }

    /// Index/field receivers are evaluated once. Reading and storing fail at
    /// the target, the operator at the `whole` statement.
    fn exec_augmented(
        &mut self,
        target: &dc::Expr,
        (op, rhs): (dc::BinOp, &dc::Expr),
        whole: &dc::Stmt,
        cx: Ctx,
    ) -> DogeResult<()> {
        let rhs = self.eval(rhs, cx)?;
        let at = target.span();
        match target {
            dc::Expr::Ident { name, .. } => {
                let current = self.read_name(cx, name)?;
                if op == dc::BinOp::Add {
                    let appended = self.append_to(cx, name, current, &rhs);
                    return self.at_stmt(appended, cx, whole);
                }
                let updated = self.at_stmt(self.binop(op, &current, &rhs), cx, whole)?;
                self.store_name(cx, name, updated);
                Ok(())
            }
            dc::Expr::Index { obj, index, .. } => {
                let recv = self.eval(obj, cx)?;
                let idx = self.eval(index, cx)?;
                let current = self.at(doge_runtime::index_get(&recv, &idx), cx, at)?;
                let updated = self.at_stmt(self.binop(op, &current, &rhs), cx, whole)?;
                self.at(index_set(&recv, &idx, updated), cx, at)
            }
            dc::Expr::Attr { obj, name, .. } => {
                let recv = self.eval(obj, cx)?;
                let current = self.at(doge_runtime::attr_get(&recv, name), cx, at)?;
                let updated = self.at_stmt(self.binop(op, &current, &rhs), cx, whole)?;
                self.at(doge_runtime::attr_set(&recv, name, updated), cx, at)
            }
            // The parser guarantees a valid augmented target.
            _ => Ok(()),
        }
    }

    /// `name += tail` (or `name = name + tail`) with `old`, the value `name` held
    /// when the statement read it: appends in place when nothing else shares it.
    fn append_to(&self, cx: Ctx, name: &str, old: Value, tail: &Value) -> DogeResult<()> {
        match self.lookup(cx, name) {
            Some(cell) => add_assign(&mut cell.borrow_mut(), old, tail),
            None => {
                let updated = add(&old, tail)?;
                self.store_name(cx, name, updated);
                Ok(())
            }
        }
    }

    fn assign_target(&mut self, target: &dc::Expr, value: Value, cx: Ctx) -> DogeResult<()> {
        match target {
            dc::Expr::Ident { name, .. } => {
                self.store_name(cx, name, value);
                Ok(())
            }
            dc::Expr::Index { obj, index, .. } => {
                let recv = self.eval(obj, cx)?;
                let idx = self.eval(index, cx)?;
                self.at(index_set(&recv, &idx, value), cx, target.span())
            }
            dc::Expr::Attr { obj, name, .. } => {
                let recv = self.eval(obj, cx)?;
                self.at(
                    doge_runtime::attr_set(&recv, name, value),
                    cx,
                    target.span(),
                )
            }
            _ => Ok(()),
        }
    }

    /// Reuses an existing cell so a closure that captured it keeps seeing updates.
    pub(crate) fn bind_name(&self, frame: &Scope, name: &str, value: Value) {
        if let Some(existing) = frame.borrow().get(name) {
            *existing.borrow_mut() = value;
            return;
        }
        frame.borrow_mut().insert(name.to_string(), cell(value));
    }

    fn store_name(&self, cx: Ctx, name: &str, value: Value) {
        if let Some(existing) = self.lookup(cx, name) {
            *existing.borrow_mut() = value;
        } else {
            cx.frame.borrow_mut().insert(name.to_string(), cell(value));
        }
    }
}
