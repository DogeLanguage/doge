//! Statement execution. Each statement runs in a [`Ctx`]: its call frame and the
//! file it belongs to. Control flow that escapes a statement (`return`, `bork`,
//! `continue`) bubbles up as a [`Flow`] the caller acts on.

use doge_compiler as dc;
use doge_runtime::{
    assert_error, bonk_error, error_value, index_set, iter_value, unpack_value, DogeResult, Value,
};

use crate::{cell, Ctx, Flow, Interp, Scope};

impl Interp {
    /// Run a block of statements, stopping early if one escapes with a non-`Normal`
    /// flow (which the caller propagates or acts on).
    pub(crate) fn exec_stmts(&mut self, stmts: &[dc::Stmt], cx: Ctx) -> DogeResult<Flow> {
        for stmt in stmts {
            match self.exec_stmt(stmt, cx)? {
                Flow::Normal => {}
                escaped => return Ok(escaped),
            }
        }
        Ok(Flow::Normal)
    }

    pub(crate) fn exec_stmt(&mut self, stmt: &dc::Stmt, cx: Ctx) -> DogeResult<Flow> {
        self.mark(cx.fid, stmt.span());
        match stmt {
            dc::Stmt::Decl {
                names, rest, expr, ..
            } => {
                let value = self.eval(expr, cx)?;
                self.bind_destructure(names, rest.as_deref(), value, cx)?;
                Ok(Flow::Normal)
            }
            dc::Stmt::ConstDecl { name, expr, .. } => {
                let value = self.eval(expr, cx)?;
                self.bind_name(cx.frame, name, value);
                Ok(Flow::Normal)
            }
            // Imports are resolved during integration; nothing to run.
            dc::Stmt::Import { .. } => Ok(Flow::Normal),
            dc::Stmt::Assign {
                targets,
                rest,
                expr,
                op,
                ..
            } => {
                self.exec_assign(targets, rest.as_ref(), expr, *op, cx)?;
                Ok(Flow::Normal)
            }
            dc::Stmt::Bark { expr, .. } => {
                let value = self.eval(expr, cx)?;
                doge_runtime::bark(&value);
                Ok(Flow::Normal)
            }
            dc::Stmt::If {
                branches,
                else_body,
                ..
            } => {
                for (cond, body) in branches {
                    if self.eval(cond, cx)?.truthy() {
                        return self.exec_stmts(body, cx);
                    }
                }
                if let Some(body) = else_body {
                    return self.exec_stmts(body, cx);
                }
                Ok(Flow::Normal)
            }
            dc::Stmt::For {
                vars,
                rest,
                iter,
                body,
                ..
            } => self.exec_for(vars, rest.as_deref(), iter, body, cx),
            dc::Stmt::While { cond, body, .. } => {
                loop {
                    self.mark(cx.fid, cond.span());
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
            dc::Stmt::FuncDef { name, .. } => {
                let value = self.make_function(name, cx);
                self.bind_name(cx.frame, name, value);
                Ok(Flow::Normal)
            }
            // Classes are registered during analysis; only top-level object
            // definitions are supported, matching the compiler.
            dc::Stmt::ObjDef { .. } => Ok(Flow::Normal),
            dc::Stmt::Try {
                body,
                err_name,
                handler,
                ..
            } => match self.exec_stmts(body, cx) {
                Ok(flow) => Ok(flow),
                Err(err) => {
                    let value = error_value(&err, &self.cur_path(), self.cur_line);
                    self.bind_name(cx.frame, err_name, value);
                    self.exec_stmts(handler, cx)
                }
            },
            dc::Stmt::Return { expr, .. } => {
                let value = match expr {
                    Some(expr) => self.eval(expr, cx)?,
                    None => Value::None,
                };
                Ok(Flow::Return(value))
            }
            dc::Stmt::Bonk { expr, .. } => {
                let value = self.eval(expr, cx)?;
                Err(bonk_error(&value))
            }
            dc::Stmt::Amaze { cond, message, .. } => {
                if self.eval(cond, cx)?.truthy() {
                    return Ok(Flow::Normal);
                }
                // The message is evaluated only on failure, mirroring the compiler.
                let message = match message {
                    Some(message) => Some(self.eval(message, cx)?),
                    None => None,
                };
                Err(assert_error(message.as_ref()))
            }
            dc::Stmt::Bork { .. } => Ok(Flow::Break),
            dc::Stmt::Continue { .. } => Ok(Flow::Continue),
            dc::Stmt::ExprStmt { expr } => {
                self.eval(expr, cx)?;
                Ok(Flow::Normal)
            }
        }
    }

    /// A `for` loop: snapshot the iterable, then bind each element (destructuring
    /// when the header names several targets) and run the body, honoring `bork`
    /// and `continue`.
    fn exec_for(
        &mut self,
        vars: &[String],
        rest: Option<&str>,
        iter: &dc::Expr,
        body: &[dc::Stmt],
        cx: Ctx,
    ) -> DogeResult<Flow> {
        let iterable = self.eval(iter, cx)?;
        for item in iter_value(&iterable)? {
            self.bind_destructure(vars, rest, item, cx)?;
            match self.exec_stmts(body, cx)? {
                Flow::Normal | Flow::Continue => {}
                Flow::Break => break,
                ret @ Flow::Return(_) => return Ok(ret),
            }
        }
        Ok(Flow::Normal)
    }

    /// Bind `value` to one or more names. A single name with no collector binds
    /// directly; anything else unpacks the value across the names plus an optional
    /// trailing `many` collector, exactly like the compiler's destructuring.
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
        let mut values = unpack_value(&value, names.len(), rest.is_some())?;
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

    /// Execute an assignment: a plain, augmented, or destructuring store into one
    /// or more targets (`name`, `xs[i]`, `x.field`).
    fn exec_assign(
        &mut self,
        targets: &[dc::Expr],
        rest: Option<&dc::Expr>,
        expr: &dc::Expr,
        op: Option<dc::BinOp>,
        cx: Ctx,
    ) -> DogeResult<()> {
        if let Some(op) = op {
            // Augmented assignment is single-target (parser-guaranteed).
            return self.exec_augmented(&targets[0], op, expr, cx);
        }
        let value = self.eval(expr, cx)?;
        if targets.len() == 1 && rest.is_none() {
            return self.assign_target(&targets[0], value, cx);
        }
        let mut values = unpack_value(&value, targets.len(), rest.is_some())?;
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

    /// `target op= rhs`: read the target once, combine it with the right-hand side,
    /// and store the result back. Index/field receivers are evaluated once.
    fn exec_augmented(
        &mut self,
        target: &dc::Expr,
        op: dc::BinOp,
        rhs: &dc::Expr,
        cx: Ctx,
    ) -> DogeResult<()> {
        let rhs = self.eval(rhs, cx)?;
        match target {
            dc::Expr::Ident { name, .. } => {
                let current = self.read_name(cx, name)?;
                let updated = self.binop(op, current, rhs)?;
                self.store_name(cx, name, updated);
                Ok(())
            }
            dc::Expr::Index { obj, index, .. } => {
                let recv = self.eval(obj, cx)?;
                let idx = self.eval(index, cx)?;
                let current = doge_runtime::index_get(&recv, &idx)?;
                let updated = self.binop(op, current, rhs)?;
                index_set(&recv, &idx, updated)
            }
            dc::Expr::Attr { obj, name, .. } => {
                let recv = self.eval(obj, cx)?;
                let current = doge_runtime::attr_get(&recv, name)?;
                let updated = self.binop(op, current, rhs)?;
                doge_runtime::attr_set(&recv, name, updated)
            }
            // The parser guarantees a valid augmented target.
            _ => Ok(()),
        }
    }

    /// Store `value` into an assignment target (`name`, `xs[i]`, or `x.field`).
    fn assign_target(&mut self, target: &dc::Expr, value: Value, cx: Ctx) -> DogeResult<()> {
        match target {
            dc::Expr::Ident { name, .. } => {
                self.store_name(cx, name, value);
                Ok(())
            }
            dc::Expr::Index { obj, index, .. } => {
                let recv = self.eval(obj, cx)?;
                let idx = self.eval(index, cx)?;
                index_set(&recv, &idx, value)
            }
            dc::Expr::Attr { obj, name, .. } => {
                let recv = self.eval(obj, cx)?;
                doge_runtime::attr_set(&recv, name, value)
            }
            _ => Ok(()),
        }
    }

    /// Declare or overwrite `name` in `frame`, reusing its existing cell so a
    /// closure that captured it keeps seeing updates.
    pub(crate) fn bind_name(&self, frame: &Scope, name: &str, value: Value) {
        if let Some(existing) = frame.borrow().get(name) {
            *existing.borrow_mut() = value;
            return;
        }
        frame.borrow_mut().insert(name.to_string(), cell(value));
    }

    /// Reassign an already-declared `name`, updating whichever scope holds it.
    fn store_name(&self, cx: Ctx, name: &str, value: Value) {
        if let Some(existing) = self.lookup(cx, name) {
            *existing.borrow_mut() = value;
        } else {
            cx.frame.borrow_mut().insert(name.to_string(), cell(value));
        }
    }
}
