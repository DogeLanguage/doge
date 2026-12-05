use doge_compiler as dc;
use doge_runtime::{
    assert_error, bonk_error, error_value, index_set, iter_value, unpack_value, DogeResult, Value,
};

use crate::names::Bind;
use crate::{Ctx, Flow, Interp};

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
                names, expr, slots, ..
            } => self.exec_decl((names.len(), slots), expr, whole, cx),
            dc::Stmt::ConstDecl { expr, slot, .. } => self.exec_const(*slot, expr, cx),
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
                iter,
                body,
                slots,
                fresh,
                ..
            } => self.exec_for((vars.len(), slots), iter, (body, fresh), whole, cx),
            dc::Stmt::While {
                cond, body, fresh, ..
            } => self.exec_while(cond, (body, fresh), cx),
            dc::Stmt::FuncDef { name, span, .. } => {
                let made = self.make_function(name, cx);
                let (value, binds) = self.at(made, cx, *span)?;
                self.bind(cx, (binds, Bind::Declare), value);
                Ok(Flow::Normal)
            }
            // Registered during analysis; the compiler supports only top-level objects.
            dc::Stmt::ObjDef { .. } => Ok(Flow::Normal),
            dc::Stmt::Try {
                body,
                catch,
                cleanup,
                ..
            } => self.exec_try(body, catch.as_ref(), cleanup.as_deref(), cx),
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
        targets: (usize, &[dc::Res]),
        expr: &dc::Expr,
        whole: &dc::Stmt,
        cx: Ctx,
    ) -> DogeResult<Flow> {
        let value = self.eval(expr, cx)?;
        let bound = self.bind_destructure(targets, value, Bind::Declare, cx);
        self.at_stmt(bound, cx, whole)?;
        Ok(Flow::Normal)
    }

    #[inline(never)]
    fn exec_const(&mut self, slot: dc::Res, expr: &dc::Expr, cx: Ctx) -> DogeResult<Flow> {
        let value = self.eval(expr, cx)?;
        self.bind(cx, (slot, Bind::Declare), value);
        Ok(Flow::Normal)
    }

    #[inline(never)]
    fn exec_bark(&mut self, expr: &dc::Expr, whole: &dc::Stmt, cx: Ctx) -> DogeResult<Flow> {
        let value = self.eval(expr, cx)?;
        let barked = doge_runtime::bark(&value, self);
        self.at_stmt(barked, cx, whole)?;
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
    fn exec_while(
        &mut self,
        cond: &dc::Expr,
        (body, fresh): (&[dc::Stmt], &[(String, dc::Res)]),
        cx: Ctx,
    ) -> DogeResult<Flow> {
        loop {
            self.at(doge_runtime::check_interrupt(), cx, cond.span())?;
            if !self.eval(cond, cx)?.truthy() {
                break;
            }
            self.renew(cx, fresh);
            match self.exec_stmts(body, cx)? {
                Flow::Normal | Flow::Continue => {}
                Flow::Break => break,
                ret @ Flow::Return(_) => return Ok(ret),
            }
        }
        Ok(Flow::Normal)
    }

    #[inline(never)]
    /// `pls`: an error from the body runs the handler, unless the program is
    /// stopping. The `anyway` block runs after either way out (but not while
    /// stopping), then the pending outcome resumes; an error inside the cleanup
    /// replaces it.
    fn exec_try(
        &mut self,
        body: &[dc::Stmt],
        catch: Option<&dc::Catch>,
        cleanup: Option<&[dc::Stmt]>,
        cx: Ctx,
    ) -> DogeResult<Flow> {
        let outcome = match (self.exec_stmts(body, cx), catch) {
            (Err(err), Some(catch)) if !doge_runtime::stopping() => {
                if catch.name.is_some() {
                    let value = error_value(&err, &self.sources);
                    self.bind(cx, (catch.slot, Bind::Fresh), value);
                }
                self.exec_stmts(&catch.body, cx)
            }
            (outcome, _) => outcome,
        };
        match cleanup {
            Some(cleanup) if !doge_runtime::stopping() => {
                self.exec_stmts(cleanup, cx)?;
                outcome
            }
            _ => outcome,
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
        let error = bonk_error(&value, self);
        Err(self.locate(error, cx, whole.error_span()))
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
        let error = assert_error(message.as_ref(), self);
        Err(self.locate(error, cx, whole.error_span()))
    }

    /// `head` is the `for … in …` line an unpacking failure underlines.
    #[inline(never)]
    fn exec_for(
        &mut self,
        targets: (usize, &[dc::Res]),
        iter: &dc::Expr,
        (body, fresh): (&[dc::Stmt], &[(String, dc::Res)]),
        head: &dc::Stmt,
        cx: Ctx,
    ) -> DogeResult<Flow> {
        let iterable = self.eval(iter, cx)?;
        for item in self.at(iter_value(iterable), cx, iter.span())? {
            self.at_stmt(doge_runtime::check_interrupt(), cx, head)?;
            self.renew(cx, fresh);
            let bound = self.bind_destructure(targets, item, Bind::Fresh, cx);
            self.at_stmt(bound, cx, head)?;
            match self.exec_stmts(body, cx)? {
                Flow::Normal | Flow::Continue => {}
                Flow::Break => break,
                ret @ Flow::Return(_) => return Ok(ret),
            }
        }
        Ok(Flow::Normal)
    }

    /// Bind `value` to the `count` leading targets and an optional trailing
    /// collector, `slots` holding each one's place in order.
    pub(crate) fn bind_destructure(
        &mut self,
        (count, slots): (usize, &[dc::Res]),
        value: Value,
        bind: Bind,
        cx: Ctx,
    ) -> DogeResult<()> {
        let rest = slots.len() > count;
        if let ([slot], false) = (slots, rest) {
            self.bind(cx, (*slot, bind), value);
            return Ok(());
        }
        let values = unpack_value(value, count, rest)?;
        for (slot, value) in slots.iter().zip(values) {
            self.bind(cx, (*slot, bind), value);
        }
        Ok(())
    }

    /// `whole` is the statement, where an unpacking or operator failure is
    /// located; storing into an item or field fails at its target. Every
    /// target's object and index evaluate first, left to right, then the right
    /// side, then the stores, left to right.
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
            #[expect(
                clippy::unreachable,
                reason = "the parser gives an augmented assignment exactly one target"
            )]
            let [target] = targets
            else {
                unreachable!("compiler bug: an augmented assignment has one target")
            };
            return self.exec_augmented(target, (op, expr), whole, cx);
        }
        if let ([target @ dc::Expr::Ident { res, .. }], None) = (targets, rest) {
            if let Some((name, tail)) = dc::self_append(target, expr) {
                let old = self.read_name(cx, name, *res)?;
                let tail = self.eval(tail, cx)?;
                let appended = self.append_to(cx, *res, old, &tail);
                return self.at_stmt(appended, cx, whole);
            }
        }
        let places = targets
            .iter()
            .chain(rest)
            .map(|target| self.place(target, cx))
            .collect::<DogeResult<Vec<_>>>()?;
        let value = self.eval(expr, cx)?;
        if let [place] = places.as_slice() {
            return self.store_place(place, value, cx);
        }
        let unpacked = unpack_value(value, targets.len(), rest.is_some());
        let values = self.at_stmt(unpacked, cx, whole)?;
        for (place, value) in places.iter().zip(values) {
            self.store_place(place, value, cx)?;
        }
        Ok(())
    }

    /// `target op= rhs`, left to right: the target's object and index, its
    /// current value, then `rhs`. Reading and storing fail at the target, the
    /// operator at the `whole` statement.
    fn exec_augmented(
        &mut self,
        target: &dc::Expr,
        (op, rhs): (dc::BinOp, &dc::Expr),
        whole: &dc::Stmt,
        cx: Ctx,
    ) -> DogeResult<()> {
        let place = self.place(target, cx)?;
        let current = match &place {
            Place::Name { name, res } => self.read_name(cx, name, *res)?,
            Place::Item { recv, idx, at } => {
                self.at(doge_runtime::index_get(recv, idx), cx, *at)?
            }
            Place::Field { recv, name, at } => {
                self.at(doge_runtime::attr_get(recv, name), cx, *at)?
            }
        };
        let rhs = self.eval(rhs, cx)?;
        if let (Place::Name { res, .. }, dc::BinOp::Add) = (&place, op) {
            let appended = self.append_to(cx, *res, current, &rhs);
            return self.at_stmt(appended, cx, whole);
        }
        let updated = self.binop(op, &current, &rhs);
        let updated = self.at_stmt(updated, cx, whole)?;
        self.store_place(&place, updated, cx)
    }

    /// Evaluate what `target` writes to: a name, or an item's or field's object
    /// (and index).
    fn place<'t>(&mut self, target: &'t dc::Expr, cx: Ctx) -> DogeResult<Place<'t>> {
        Ok(match target {
            dc::Expr::Index { obj, index, .. } => {
                let recv = self.eval(obj, cx)?;
                let idx = self.eval(index, cx)?;
                Place::Item {
                    recv,
                    idx,
                    at: target.span(),
                }
            }
            dc::Expr::Attr { obj, name, .. } => Place::Field {
                recv: self.eval(obj, cx)?,
                name,
                at: target.span(),
            },
            dc::Expr::Ident { name, res, .. } => Place::Name { name, res: *res },
            #[expect(
                clippy::unreachable,
                reason = "the parser accepts only a name, an item or a field as a target"
            )]
            _ => unreachable!("compiler bug: the parser guarantees a valid assign target"),
        })
    }

    fn store_place(&mut self, place: &Place, value: Value, cx: Ctx) -> DogeResult<()> {
        match place {
            Place::Name { res, .. } => {
                self.store(cx, *res, value);
                Ok(())
            }
            Place::Item { recv, idx, at } => self.at(index_set(recv, idx, value), cx, *at),
            Place::Field { recv, name, at } => {
                let set = doge_runtime::attr_set_member(recv, name, value, &|cid, n| {
                    self.class_const(cid, n).is_some()
                });
                self.at(set, cx, *at)
            }
        }
    }
}

/// An assignment target with its object (and index) already evaluated.
enum Place<'t> {
    Name {
        name: &'t str,
        res: dc::Res,
    },
    Item {
        recv: Value,
        idx: Value,
        at: dc::Span,
    },
    Field {
        recv: Value,
        name: &'t str,
        at: dc::Span,
    },
}
