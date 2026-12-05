use super::*;

/// rustc's MIR gives every failure exit of a statement its own copy of the drops
/// for the values that statement still holds, so a statement holding `n` values
/// across `n` exits compiles in time quadratic in `n`. These shapes keep both
/// bounded by the source's bracket nesting: an operator or postfix chain becomes
/// one statement per link, and a sequence whose later items can fail is pushed
/// item by item.
impl Codegen {
    /// `expr` with an operator or postfix chain of two or more links evaluated
    /// through one `chain` local, a statement per link.
    pub(super) fn expr(&self, expr: &Expr, emit: &Emit) -> String {
        if emit.chain_head.get() == Some(std::ptr::from_ref(expr)) {
            return "chain".to_string();
        }
        let mut links = Vec::new();
        let mut at = expr;
        while let Some(head) = self.link_head(at, emit) {
            links.push(at);
            at = head;
        }
        if links.len() < 2 {
            return self.expr_node(expr, emit);
        }
        let saved = emit.chain_head.get();
        let bottom = links[links.len() - 1];
        let mut out = format!("{{ let mut chain = {}; ", self.expr_node(bottom, emit));
        for pair in links.windows(2).rev() {
            emit.chain_head.set(Some(std::ptr::from_ref(pair[1])));
            out.push_str(&format!("chain = {}; ", self.expr_node(pair[0], emit)));
        }
        emit.chain_head.set(saved);
        out.push_str("chain }");
        out
    }

    /// The operand a chain link is applied to: an operator's left operand, or the
    /// value an index, slice, attribute read, or call is made on. A module member
    /// (`nerd.sqrt`, `utils.square`) and a call by name are not links.
    fn link_head<'e>(&self, expr: &'e Expr, emit: &Emit) -> Option<&'e Expr> {
        let value_member = |obj: &'e Expr| (!self.names_module(obj, emit)).then_some(obj);
        match expr {
            Expr::Binary { lhs, .. } => Some(lhs),
            Expr::Index { obj, .. } | Expr::Slice { obj, .. } => Some(obj),
            Expr::Attr { obj, .. } => value_member(obj),
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Ident { .. } => None,
                Expr::Attr { obj, .. } => value_member(obj),
                other => Some(other),
            },
            _ => None,
        }
    }

    fn names_module(&self, obj: &Expr, emit: &Emit) -> bool {
        emit.import(obj).is_some()
    }
}

/// A `Vec` holding `parts` in order. It never emits `vec!`: generated code
/// nests one of these per nested literal or call, and a macro there would run
/// into rustc's recursion limit long before the parser's nesting cap.
pub(super) fn vec_literal(parts: &[String]) -> String {
    if parts.is_empty() {
        return "Vec::new()".to_string();
    }
    format!("Vec::from([{}])", parts.join(", "))
}

/// A `Vec<Value>` of `parts`, in order: a [`vec_literal`], or, when a part after the first
/// can fail while earlier ones are held, pushed one statement per part.
pub(super) fn sequence(parts: Vec<String>, later_may_fail: bool) -> String {
    if !later_may_fail {
        return vec_literal(&parts);
    }
    let mut out = format!("{{ let mut items = Vec::with_capacity({}); ", parts.len());
    for part in parts {
        out.push_str(&format!("items.push({part}); "));
    }
    out.push_str("items }");
    out
}

/// Whether any of `exprs` after the first can fail.
pub(super) fn later_may_fail<'e>(exprs: impl IntoIterator<Item = &'e Expr>) -> bool {
    exprs.into_iter().skip(1).any(may_fail)
}

/// Whether an interpolation part can fail: a hole whose expression can, or one
/// with a format spec, which the value may not suit.
pub(super) fn part_may_fail(part: &InterpPart) -> bool {
    match part {
        InterpPart::Lit(_) => false,
        InterpPart::Expr(hole, spec) => spec.is_some() || may_fail(hole),
    }
}

/// Whether the code emitted for `expr` can fail, conservatively: only literals,
/// names, and what is built from them alone never do.
pub(super) fn may_fail(expr: &Expr) -> bool {
    match expr {
        Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Str { .. }
        | Expr::Bool { .. }
        | Expr::None { .. }
        | Expr::Ident { .. } => false,
        Expr::List { items, .. } => items.iter().any(may_fail),
        Expr::Binary {
            op: BinOp::And | BinOp::Or,
            lhs,
            rhs,
            ..
        } => may_fail(lhs) || may_fail(rhs),
        Expr::Ternary {
            cond,
            then,
            otherwise,
            ..
        } => may_fail(cond) || may_fail(then) || may_fail(otherwise),
        Expr::StrInterp { parts, .. } => parts.iter().any(part_may_fail),
        _ => true,
    }
}
