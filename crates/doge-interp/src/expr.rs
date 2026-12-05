//! Every operator and access routes to the same `doge-runtime` function the
//! generated Rust would call, so results match the compiled program exactly.

use doge_compiler as dc;
use doge_runtime::{
    add, attr_get_member, bitand, bitnot, bitor, bitxor, div, eq, floordiv, format_value, ge, gt,
    in_, index_get, interp, le, lt, mul, ne, neg, not_, not_in, not_set, pow, rem, shl, shr,
    slice_get, sub, ClassConsts, DogeError, DogeResult, FormatSpec, Value,
};

use crate::Interp;
use crate::{natives, Ctx, ModuleRef};

impl Interp {
    /// Each operation's own failure is located at its expression; a failure
    /// from an operand already carries its site. Every arm that holds values
    /// across a nested evaluation is its own function, so the frame this
    /// recursion repeats stays small (a test pins its budget per level).
    pub(crate) fn eval(&mut self, expr: &dc::Expr, cx: Ctx) -> DogeResult<Value> {
        match expr {
            dc::Expr::Int { value, .. } => Ok(match i64::try_from(value) {
                Ok(small) => Value::int(small),
                Err(_) => self.literals.shared(
                    std::ptr::from_ref(value) as usize,
                    || Value::int(value),
                    |pooled| matches!(pooled, Value::Int(n) if *n.big() == *value),
                ),
            }),
            dc::Expr::Float { value, .. } => Ok(Value::Float(*value)),
            dc::Expr::Str { value, .. } => Ok(self.str_literal(value)),
            dc::Expr::Bool { value, .. } => Ok(Value::Bool(*value)),
            dc::Expr::None { .. } => Ok(Value::None),
            dc::Expr::Ident { name, span, res } => {
                self.at(self.eval_ident(name, *res, cx), cx, *span)
            }
            dc::Expr::List { items, .. } => self.eval_list(items, cx),
            dc::Expr::Set { items, span } => self.eval_set(items, *span, cx),
            dc::Expr::Dict { entries, span } => self.eval_dict(entries, *span, cx),
            dc::Expr::Binary { op, lhs, rhs, span } => self.eval_binary(*op, lhs, rhs, *span, cx),
            dc::Expr::Unary { op, operand, span } => self.eval_unary(*op, operand, *span, cx),
            dc::Expr::Call {
                callee,
                args,
                kwargs,
                span,
            } => self.eval_call(callee, (args, kwargs), *span, cx),
            dc::Expr::Index { obj, index, span } => self.eval_index(obj, index, *span, cx),
            dc::Expr::Slice {
                obj,
                start,
                end,
                step,
                span,
            } => self.eval_slice(obj, [start, end, step], *span, cx),
            dc::Expr::Ternary {
                cond,
                then,
                otherwise,
                ..
            } => self.eval_ternary(cond, then, otherwise, cx),
            dc::Expr::Attr { obj, name, span } => self.eval_attr(obj, name, *span, cx),
            dc::Expr::SuperCall {
                method,
                args,
                kwargs,
                span,
                receiver,
                ..
            } => self.eval_super_call((method, *receiver), (args, kwargs), *span, cx),
            dc::Expr::StrInterp { parts, span } => self.eval_str_interp(parts, *span, cx),
            dc::Expr::Lambda { span, .. } => self.eval_lambda(*span, cx),
            dc::Expr::Comprehension {
                kind,
                clauses,
                span,
                frame,
            } => self.eval_comprehension((kind, clauses), frame, *span, cx),
            #[expect(
                clippy::unreachable,
                reason = "the parser makes a spread only as a call argument, which calls evaluate"
            )]
            dc::Expr::Spread { .. } => {
                unreachable!("compiler bug: the parser makes a spread only as a call argument")
            }
        }
    }

    #[inline(never)]
    fn eval_list(&mut self, items: &[dc::Expr], cx: Ctx) -> DogeResult<Value> {
        self.eval_items(items, cx).map(Value::list)
    }

    fn eval_items(&mut self, items: &[dc::Expr], cx: Ctx) -> DogeResult<Vec<Value>> {
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            values.push(self.eval(item, cx)?);
        }
        Ok(values)
    }

    #[inline(never)]
    fn eval_set(&mut self, items: &[dc::Expr], span: dc::Span, cx: Ctx) -> DogeResult<Value> {
        let values = self.eval_items(items, cx)?;
        self.at(Value::set_from_items(values), cx, span)
    }

    #[inline(never)]
    fn eval_dict(
        &mut self,
        entries: &[(dc::Expr, dc::Expr)],
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        let mut pairs = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            let key = self.eval(key, cx)?;
            let value = self.eval(value, cx)?;
            pairs.push((key, value));
        }
        self.at(Value::dict_from_pairs(pairs), cx, span)
    }

    fn eval_unary(
        &mut self,
        op: dc::UnOp,
        operand: &dc::Expr,
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        let value = self.eval(operand, cx)?;
        let result = match op {
            dc::UnOp::Not => not_(&value),
            dc::UnOp::Neg => neg(&value),
            dc::UnOp::BitNot => bitnot(&value),
        };
        self.at(result, cx, span)
    }

    fn eval_index(
        &mut self,
        obj: &dc::Expr,
        index: &dc::Expr,
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        let recv = self.eval(obj, cx)?;
        let idx = self.eval(index, cx)?;
        self.at(index_get(&recv, &idx), cx, span)
    }

    #[inline(never)]
    fn eval_slice(
        &mut self,
        obj: &dc::Expr,
        [start, end, step]: [&Option<Box<dc::Expr>>; 3],
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        let recv = self.eval(obj, cx)?;
        let start = self.eval_opt(start, cx)?;
        let end = self.eval_opt(end, cx)?;
        let step = self.eval_opt(step, cx)?;
        self.at(slice_get(&recv, &start, &end, &step), cx, span)
    }

    fn eval_ternary(
        &mut self,
        cond: &dc::Expr,
        then: &dc::Expr,
        otherwise: &dc::Expr,
        cx: Ctx,
    ) -> DogeResult<Value> {
        if self.eval(cond, cx)?.truthy() {
            self.eval(then, cx)
        } else {
            self.eval(otherwise, cx)
        }
    }

    /// Joining the pieces runs each object's `show` hook, which fails at the
    /// whole string.
    #[inline(never)]
    fn eval_str_interp(
        &mut self,
        parts: &[dc::InterpPart],
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        let mut rendered = Vec::with_capacity(parts.len());
        for part in parts {
            match part {
                dc::InterpPart::Lit(text) => rendered.push(self.str_literal(text)),
                dc::InterpPart::Expr(hole, None) => rendered.push(self.eval(hole, cx)?),
                dc::InterpPart::Expr(hole, Some(spec)) => {
                    let value = self.eval(hole, cx)?;
                    let formatted = format_value(&value, &runtime_spec(spec), self);
                    rendered.push(self.at(formatted, cx, spec.span)?);
                }
            }
        }
        let joined = interp(&rendered, self);
        self.at(joined, cx, span)
    }

    fn str_literal(&mut self, text: &str) -> Value {
        self.literals.shared(
            text.as_ptr() as usize,
            || Value::str(text),
            |pooled| matches!(pooled, Value::Str(s) if s.as_str() == text),
        )
    }

    fn eval_opt(&mut self, expr: &Option<Box<dc::Expr>>, cx: Ctx) -> DogeResult<Value> {
        match expr {
            Some(expr) => self.eval(expr, cx),
            None => Ok(Value::None),
        }
    }

    fn eval_ident(&self, name: &str, res: dc::Res, cx: Ctx) -> DogeResult<Value> {
        let found = match res {
            dc::Res::Builtin(at) => self
                .builtin_ids
                .get(at as usize)
                .map(|id| Value::function(*id as u32, name, Vec::new())),
            dc::Res::Class => self.class_named(cx.fid, name).map(|cid| {
                let ctor = self.class(cid).ctor_fn_id;
                Value::class(ctor as u32, name)
            }),
            dc::Res::Module | dc::Res::Unresolved => None,
            _ => return self.read_name(cx, name, res),
        };
        // The checker rejects a module name used as a value; still no panic here.
        found.ok_or_else(|| DogeError::type_error(format!("cannot use {name} as a value")))
    }

    fn eval_binary(
        &mut self,
        op: dc::BinOp,
        lhs: &dc::Expr,
        rhs: &dc::Expr,
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        match op {
            dc::BinOp::And => self.eval_logic(false, lhs, rhs, cx),
            dc::BinOp::Or => self.eval_logic(true, lhs, rhs, cx),
            _ => {
                let left = self.eval(lhs, cx)?;
                let right = self.eval(rhs, cx)?;
                let result = self.binop(op, &left, &right);
                self.at(result, cx, span)
            }
        }
    }

    /// `and` (`decided_by` false) and `or` (true) short-circuit when the left
    /// side is `decided_by`, and yield a Bool, matching the compiler.
    fn eval_logic(
        &mut self,
        decided_by: bool,
        lhs: &dc::Expr,
        rhs: &dc::Expr,
        cx: Ctx,
    ) -> DogeResult<Value> {
        if self.eval(lhs, cx)?.truthy() == decided_by {
            return Ok(Value::Bool(decided_by));
        }
        Ok(Value::Bool(self.eval(rhs, cx)?.truthy()))
    }

    pub(crate) fn binop(&mut self, op: dc::BinOp, l: &Value, r: &Value) -> DogeResult<Value> {
        match op {
            dc::BinOp::Add => add(l, r, self),
            dc::BinOp::Sub => sub(l, r),
            dc::BinOp::Mul => mul(l, r),
            dc::BinOp::Div => div(l, r),
            dc::BinOp::FloorDiv => floordiv(l, r),
            dc::BinOp::Rem => rem(l, r),
            dc::BinOp::Pow => pow(l, r),
            dc::BinOp::BitAnd => bitand(l, r),
            dc::BinOp::BitOr => bitor(l, r),
            dc::BinOp::BitXor => bitxor(l, r),
            dc::BinOp::Shl => shl(l, r),
            dc::BinOp::Shr => shr(l, r),
            dc::BinOp::Eq => eq(l, r, self),
            dc::BinOp::NotEq => ne(l, r, self),
            dc::BinOp::Lt => lt(l, r),
            dc::BinOp::LtEq => le(l, r),
            dc::BinOp::Gt => gt(l, r),
            dc::BinOp::GtEq => ge(l, r),
            dc::BinOp::In => in_(l, r, self),
            dc::BinOp::NotIn => not_in(l, r, self),
            #[expect(
                clippy::unreachable,
                reason = "eval_binary short-circuits and/or, and no augmented assignment uses them"
            )]
            dc::BinOp::And | dc::BinOp::Or => {
                unreachable!(
                    "compiler bug: eval_binary short-circuits and/or, so binop never sees them"
                )
            }
        }
    }

    #[inline(never)]
    fn eval_attr(
        &mut self,
        obj: &dc::Expr,
        name: &str,
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        if let Some((module, base)) = self.module_base(obj, cx) {
            let member = self.eval_module_member(module, base, name);
            return self.at(member, cx, span);
        }
        if let Some(class_id) = self.class_ref(obj, cx) {
            #[expect(
                clippy::expect_used,
                reason = "the checker rejects a class constant no class of the chain defines"
            )]
            let read = self
                .class_const(class_id, name)
                .expect("compiler bug: the checker rejects an unknown class constant");
            return self.at(read, cx, span);
        }
        let recv = self.eval(obj, cx)?;
        // A bare `obj.name` read binds a method when there is no such field.
        let consts = ClassConsts {
            class_of: &|ctor| self.class_of_ctor(ctor),
            read: &|cid| self.class_const(cid, name),
        };
        let read = attr_get_member(
            &recv,
            name,
            &|cid, n| self.method_of(cid, n).is_some(),
            &consts,
        );
        self.at(read, cx, span)
    }

    /// The module `obj` names, when the resolver bound it to one.
    pub(crate) fn module_base<'e>(
        &self,
        obj: &'e dc::Expr,
        cx: Ctx,
    ) -> Option<(ModuleRef, &'e str)> {
        let dc::Expr::Ident {
            name,
            res: dc::Res::Module,
            ..
        } = obj
        else {
            return None;
        };
        Some((self.import_ref(cx.fid, name)?, name))
    }

    fn eval_module_member(&self, module: ModuleRef, base: &str, member: &str) -> DogeResult<Value> {
        match module {
            ModuleRef::Stdlib(m) => {
                if let Some(value) = natives::module_const(m, member) {
                    return Ok(value);
                }
                if let Some(id) = self
                    .module_fn_ids
                    .get(&(m.name.to_string(), member.to_string()))
                {
                    return Ok(Value::function(
                        *id as u32,
                        &format!("{}.{member}", m.name),
                        Vec::new(),
                    ));
                }
                Err(DogeError::attr_error(format!(
                    "{base} has no member {member}"
                )))
            }
            ModuleRef::User(mfid) => {
                // Named for the qualified path but sharing the class's constructor id.
                if let Some(cid) = self.class_id_in(mfid, member) {
                    let ctor = self.class(cid).ctor_fn_id;
                    return Ok(Value::class(ctor as u32, &format!("{base}.{member}")));
                }
                if self.globals(mfid).slot(member).is_none() {
                    return Err(DogeError::attr_error(format!(
                        "{base} has no member {member}"
                    )));
                }
                self.global(mfid, member)
                    .ok_or_else(|| not_set(&format!("{base}.{member}")))
            }
        }
    }
}

/// The runtime's copy of a spec the compiler read.
fn runtime_spec(spec: &dc::FormatSpec) -> FormatSpec {
    let dc::FormatSpec {
        fill,
        align,
        sign,
        zero,
        width,
        grouping,
        precision,
        kind,
        span: _,
    } = *spec;
    FormatSpec {
        fill,
        align,
        sign,
        zero,
        width,
        grouping,
        precision,
        kind,
    }
}
