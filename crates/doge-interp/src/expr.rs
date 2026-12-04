//! Every operator and access routes to the same `doge-runtime` function the
//! generated Rust would call, so results match the compiled program exactly.

use doge_compiler as dc;
use doge_runtime::{
    add, attr_get_or_bind, bitand, bitnot, bitor, bitxor, div, eq, floordiv, ge, gt, in_,
    index_get, interp, le, lt, mul, ne, neg, not_, not_in, pow, rem, shl, shr, slice_get, sub,
    DogeError, DogeResult, Value,
};

use crate::Interp;
use crate::{natives, Ctx, ModuleRef};

impl Interp {
    /// Each operation's own failure is located at its expression; a failure
    /// from an operand already carries its site.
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
            dc::Expr::Ident { name, span } => self.at(self.eval_ident(name, cx), cx, *span),
            dc::Expr::List { items, .. } => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(self.eval(item, cx)?);
                }
                Ok(Value::list(values))
            }
            dc::Expr::Dict { entries, span } => {
                let mut pairs = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    let key = self.eval(key, cx)?;
                    let value = self.eval(value, cx)?;
                    pairs.push((key, value));
                }
                self.at(Value::dict_from_pairs(pairs), cx, *span)
            }
            dc::Expr::Binary { op, lhs, rhs, span } => self.eval_binary(*op, lhs, rhs, *span, cx),
            dc::Expr::Unary { op, operand, span } => {
                let value = self.eval(operand, cx)?;
                let result = match op {
                    dc::UnOp::Not => not_(&value),
                    dc::UnOp::Neg => neg(&value),
                    dc::UnOp::BitNot => bitnot(&value),
                };
                self.at(result, cx, *span)
            }
            dc::Expr::Call {
                callee,
                args,
                kwargs,
                span,
            } => self.eval_call(callee, (args, kwargs), *span, cx),
            dc::Expr::Index { obj, index, span } => {
                let recv = self.eval(obj, cx)?;
                let idx = self.eval(index, cx)?;
                self.at(index_get(&recv, &idx), cx, *span)
            }
            dc::Expr::Slice {
                obj,
                start,
                end,
                step,
                span,
            } => {
                let recv = self.eval(obj, cx)?;
                let start = self.eval_opt(start, cx)?;
                let end = self.eval_opt(end, cx)?;
                let step = self.eval_opt(step, cx)?;
                self.at(slice_get(&recv, &start, &end, &step), cx, *span)
            }
            dc::Expr::Ternary {
                cond,
                then,
                otherwise,
                ..
            } => {
                if self.eval(cond, cx)?.truthy() {
                    self.eval(then, cx)
                } else {
                    self.eval(otherwise, cx)
                }
            }
            dc::Expr::Attr { obj, name, span } => self.eval_attr(obj, name, *span, cx),
            dc::Expr::SuperCall { method, args, span } => {
                self.eval_super_call(method, args, *span, cx)
            }
            dc::Expr::StrInterp { parts, .. } => {
                let mut rendered = Vec::with_capacity(parts.len());
                for part in parts {
                    match part {
                        dc::InterpPart::Lit(text) => rendered.push(self.str_literal(text)),
                        dc::InterpPart::Expr(hole) => rendered.push(self.eval(hole, cx)?),
                    }
                }
                Ok(interp(&rendered))
            }
        }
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

    fn eval_ident(&self, name: &str, cx: Ctx) -> DogeResult<Value> {
        if let Some(cell) = self.lookup(cx, name) {
            return Ok(cell.borrow().clone());
        }
        if let Some(id) = self.builtin_ids.get(name) {
            return Ok(Value::function(*id as u32, name, Vec::new()));
        }
        if let Some(cid) = self.class_id_in(cx.fid, name) {
            let ctor = self.classes[cid as usize].ctor_fn_id;
            return Ok(Value::class(ctor as u32, name));
        }
        // The checker rejects a module name used as a value; still no panic here.
        Err(DogeError::type_error(format!(
            "cannot use {name} as a value"
        )))
    }

    pub(crate) fn read_name(&self, cx: Ctx, name: &str) -> DogeResult<Value> {
        self.lookup(cx, name)
            .map(|c| c.borrow().clone())
            .ok_or_else(|| DogeError::type_error(format!("doge does not know the name {name}")))
    }

    /// `and`/`or` short-circuit and yield a Bool, matching the compiler.
    fn eval_binary(
        &mut self,
        op: dc::BinOp,
        lhs: &dc::Expr,
        rhs: &dc::Expr,
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        match op {
            dc::BinOp::And => {
                let left = self.eval(lhs, cx)?;
                if !left.truthy() {
                    Ok(Value::Bool(false))
                } else {
                    Ok(Value::Bool(self.eval(rhs, cx)?.truthy()))
                }
            }
            dc::BinOp::Or => {
                let left = self.eval(lhs, cx)?;
                if left.truthy() {
                    Ok(Value::Bool(true))
                } else {
                    Ok(Value::Bool(self.eval(rhs, cx)?.truthy()))
                }
            }
            _ => {
                let left = self.eval(lhs, cx)?;
                let right = self.eval(rhs, cx)?;
                self.at(self.binop(op, &left, &right), cx, span)
            }
        }
    }

    pub(crate) fn binop(&self, op: dc::BinOp, l: &Value, r: &Value) -> DogeResult<Value> {
        match op {
            dc::BinOp::Add => add(l, r),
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
            dc::BinOp::Eq => eq(l, r),
            dc::BinOp::NotEq => ne(l, r),
            dc::BinOp::Lt => lt(l, r),
            dc::BinOp::LtEq => le(l, r),
            dc::BinOp::Gt => gt(l, r),
            dc::BinOp::GtEq => ge(l, r),
            dc::BinOp::In => in_(l, r),
            dc::BinOp::NotIn => not_in(l, r),
            dc::BinOp::And | dc::BinOp::Or => {
                unreachable!(
                    "compiler bug: eval_binary short-circuits and/or, so binop never sees them"
                )
            }
        }
    }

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
        let recv = self.eval(obj, cx)?;
        // A bare `obj.name` read binds a method when there is no such field.
        let read = attr_get_or_bind(&recv, name, &|cid, n| self.resolve_method(cid, n).is_some());
        self.at(read, cx, span)
    }

    /// `obj` names a module only when no local or global variable shadows it.
    pub(crate) fn module_base<'e>(
        &self,
        obj: &'e dc::Expr,
        cx: Ctx,
    ) -> Option<(ModuleRef, &'e str)> {
        let dc::Expr::Ident { name, .. } = obj else {
            return None;
        };
        if self.lookup(cx, name).is_some() {
            return None;
        }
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
                    let ctor = self.classes[cid as usize].ctor_fn_id;
                    return Ok(Value::class(ctor as u32, &format!("{base}.{member}")));
                }
                self.global(mfid, member)
                    .map(|c| c.borrow().clone())
                    .ok_or_else(|| DogeError::attr_error(format!("{base} has no member {member}")))
            }
        }
    }
}
