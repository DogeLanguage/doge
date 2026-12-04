//! Queries over the tree that several passes share: the expressions a node
//! holds, the functions a body defines, and the shapes both engines special-case.

use super::{for_each_child_block, BinOp, Expr, FrameLayout, InterpPart, Params, Span, Stmt};

/// Whether evaluating `expr` calls anything: a function, method, constructor,
/// or `super` method, any of which can run user code.
pub fn contains_call(expr: &Expr) -> bool {
    matches!(expr, Expr::Call { .. } | Expr::SuperCall { .. })
        || child_exprs(expr).into_iter().any(contains_call)
}

/// The expressions directly inside `expr`, in evaluation order.
pub(crate) fn child_exprs(expr: &Expr) -> Vec<&Expr> {
    match expr {
        Expr::List { items, .. } => items.iter().collect(),
        Expr::Dict { entries, .. } => entries.iter().flat_map(|(k, v)| [k, v]).collect(),
        Expr::Binary { lhs, rhs, .. } => vec![lhs, rhs],
        Expr::Unary { operand, .. } => vec![operand],
        Expr::Call {
            callee,
            args,
            kwargs,
            ..
        } => std::iter::once(callee.as_ref())
            .chain(args)
            .chain(kwargs.iter().map(|(_, value)| value))
            .collect(),
        Expr::Index { obj, index, .. } => vec![obj, index],
        Expr::Slice {
            obj,
            start,
            end,
            step,
            ..
        } => std::iter::once(obj)
            .chain([start, end, step].into_iter().flatten())
            .map(|e| e.as_ref())
            .collect(),
        Expr::Ternary {
            cond,
            then,
            otherwise,
            ..
        } => vec![cond, then, otherwise],
        Expr::Attr { obj, .. } => vec![obj],
        Expr::SuperCall { args, .. } => args.iter().collect(),
        Expr::StrInterp { parts, .. } => parts
            .iter()
            .filter_map(|part| match part {
                InterpPart::Expr(hole) => Some(hole),
                InterpPart::Lit(_) => None,
            })
            .collect(),
        // Listed explicitly so a new expression that holds others cannot be
        // silently dropped from capture analysis.
        Expr::Ident { .. }
        | Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Str { .. }
        | Expr::Bool { .. }
        | Expr::None { .. } => Vec::new(),
    }
}

/// Call `f` with each expression `stmt` holds itself, in evaluation order: not
/// the ones in its blocks or in a nested function's or object's body. The match
/// has no wildcard so a new expression-holding statement cannot be missed.
pub(crate) fn for_each_stmt_expr<'a>(stmt: &'a Stmt, f: &mut impl FnMut(&'a Expr)) {
    match stmt {
        Stmt::Decl { expr, .. }
        | Stmt::ConstDecl { expr, .. }
        | Stmt::Bark { expr, .. }
        | Stmt::Bonk { expr, .. }
        | Stmt::ExprStmt { expr } => f(expr),
        Stmt::Assign {
            targets,
            rest,
            expr,
            ..
        } => {
            f(expr);
            targets.iter().chain(rest).for_each(f);
        }
        Stmt::If { branches, .. } => branches.iter().for_each(|(cond, _)| f(cond)),
        Stmt::For { iter: expr, .. } | Stmt::While { cond: expr, .. } => f(expr),
        Stmt::Return { expr, .. } => expr.iter().for_each(f),
        Stmt::Amaze { cond, message, .. } => {
            f(cond);
            message.iter().for_each(f);
        }
        Stmt::Import { .. }
        | Stmt::Try { .. }
        | Stmt::Bork { .. }
        | Stmt::Continue { .. }
        | Stmt::FuncDef { .. }
        | Stmt::ObjDef { .. } => {}
    }
}

/// A borrowed view of one `such name:` definition.
#[derive(Clone, Copy)]
pub struct FuncDefRef<'a> {
    pub name: &'a str,
    pub params: &'a Params,
    pub body: &'a [Stmt],
    pub span: Span,
    pub frame: &'a FrameLayout,
}

impl<'a> FuncDefRef<'a> {
    /// The definition `stmt` makes, if it is a `such name:` function.
    pub fn of(stmt: &'a Stmt) -> Option<FuncDefRef<'a>> {
        match stmt {
            Stmt::FuncDef {
                name,
                params,
                body,
                span,
                frame,
            } => Some(FuncDefRef {
                name,
                params,
                body,
                span: *span,
                frame,
            }),
            _ => None,
        }
    }
}

/// The nested functions defined directly in this scope, crossing `if`/`for`/
/// `while`/`pls` blocks (their names leak out of blocks) but never another
/// function's body.
pub fn child_funcdefs(stmts: &[Stmt]) -> Vec<FuncDefRef<'_>> {
    let mut out = Vec::new();
    collect_child_funcdefs(stmts, &mut out);
    out
}

fn collect_child_funcdefs<'a>(stmts: &'a [Stmt], out: &mut Vec<FuncDefRef<'a>>) {
    for stmt in stmts {
        out.extend(FuncDefRef::of(stmt));
        for_each_child_block(stmt, &mut |block| collect_child_funcdefs(block, out));
    }
}

/// `name = name + tail`: the assignment both engines run as `name += tail`, so
/// a value built piece by piece is appended to in place.
pub fn self_append<'e>(target: &'e Expr, value: &'e Expr) -> Option<(&'e str, &'e Expr)> {
    let (
        Expr::Ident { name, .. },
        Expr::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
            ..
        },
    ) = (target, value)
    else {
        return None;
    };
    match lhs.as_ref() {
        Expr::Ident { name: read, .. } if read == name => Some((name, rhs)),
        _ => None,
    }
}
