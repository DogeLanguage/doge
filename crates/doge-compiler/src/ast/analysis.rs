//! The free-name and nested-function queries that drive closure capture. They
//! live next to the AST so codegen and `doge-interp` share them without
//! depending on each other.

use std::collections::HashSet;

use super::{for_each_child_block, hoisted_names, BinOp, Expr, InterpPart, Params, Span, Stmt};

/// Every identifier referenced anywhere in an expression (attribute names are
/// dynamic, not variables, so they are not collected).
pub fn expr_idents(expr: &Expr, out: &mut HashSet<String>) {
    if let Expr::Ident { name, .. } = expr {
        out.insert(name.clone());
    }
    for child in child_exprs(expr) {
        expr_idents(child, out);
    }
}

/// Whether evaluating `expr` calls anything: a function, method, constructor,
/// or `super` method, any of which can run user code.
pub fn contains_call(expr: &Expr) -> bool {
    matches!(expr, Expr::Call { .. } | Expr::SuperCall { .. })
        || child_exprs(expr).into_iter().any(contains_call)
}

/// The expressions directly inside `expr`, in evaluation order.
fn child_exprs(expr: &Expr) -> Vec<&Expr> {
    match expr {
        Expr::List { items, .. } | Expr::Set { items, .. } => items.iter().collect(),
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

/// Names referenced in a body, plus the free names of every nested function it
/// contains (which the enclosing scope must supply). A nested function's own
/// body is folded in through its free set, not descended into.
pub fn collect_used(stmts: &[Stmt], used: &mut HashSet<String>) {
    collect_names(stmts, used, true);
}

/// Like [`collect_used`], but a name only assigned with a plain `=` is not
/// counted: the names a body reads.
pub(crate) fn collect_reads(stmts: &[Stmt], read: &mut HashSet<String>) {
    collect_names(stmts, read, false);
}

fn collect_names(stmts: &[Stmt], used: &mut HashSet<String>, plain_targets: bool) {
    for stmt in stmts {
        match stmt {
            Stmt::Decl { expr, .. }
            | Stmt::ConstDecl { expr, .. }
            | Stmt::Bark { expr, .. }
            | Stmt::Bonk { expr, .. }
            | Stmt::ExprStmt { expr } => expr_idents(expr, used),
            Stmt::Assign {
                targets,
                rest,
                expr,
                op,
                ..
            } => {
                for target in targets.iter().chain(rest) {
                    let plain = op.is_none() && matches!(target, Expr::Ident { .. });
                    if plain_targets || !plain {
                        expr_idents(target, used);
                    }
                }
                expr_idents(expr, used);
            }
            Stmt::If {
                branches,
                else_body,
                ..
            } => {
                for (cond, body) in branches {
                    expr_idents(cond, used);
                    collect_names(body, used, plain_targets);
                }
                if let Some(body) = else_body {
                    collect_names(body, used, plain_targets);
                }
            }
            Stmt::For { iter, body, .. } => {
                expr_idents(iter, used);
                collect_names(body, used, plain_targets);
            }
            Stmt::While { cond, body, .. } => {
                expr_idents(cond, used);
                collect_names(body, used, plain_targets);
            }
            Stmt::Try { body, handler, .. } => {
                collect_names(body, used, plain_targets);
                collect_names(handler, used, plain_targets);
            }
            Stmt::Return { expr, .. } => {
                if let Some(expr) = expr {
                    expr_idents(expr, used);
                }
            }
            Stmt::Amaze { cond, message, .. } => {
                expr_idents(cond, used);
                if let Some(message) = message {
                    expr_idents(message, used);
                }
            }
            Stmt::FuncDef { params, body, .. } => {
                for name in free_names(&params.binding_names(), body) {
                    used.insert(name);
                }
            }
            // Reference no names from the enclosing scope; listed explicitly so a
            // new statement that can is not silently missed by capture analysis.
            Stmt::Import { .. }
            | Stmt::Bork { .. }
            | Stmt::Continue { .. }
            | Stmt::ObjDef { .. } => {}
        }
    }
}

/// The names a function body references but does not bind: what it needs from
/// an enclosing scope, or globals and builtins.
pub fn free_names(params: &[String], body: &[Stmt]) -> HashSet<String> {
    let mut bound: HashSet<String> = params.iter().cloned().collect();
    for name in hoisted_names(body) {
        bound.insert(name);
    }
    let mut used = HashSet::new();
    collect_used(body, &mut used);
    used.retain(|name| !bound.contains(name));
    used
}

/// A borrowed view of one `such name:` definition.
#[derive(Clone, Copy)]
pub struct FuncDefRef<'a> {
    pub name: &'a str,
    pub params: &'a Params,
    pub body: &'a [Stmt],
    pub span: Span,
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
            } => Some(FuncDefRef {
                name,
                params,
                body,
                span: *span,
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

/// The subset of a scope's own bound names that must be shared cells: every
/// nested-function name, plus any local or parameter a nested closure captures.
pub fn celled_locals(params: &[String], body: &[Stmt]) -> HashSet<String> {
    let mut candidates: HashSet<String> = params.iter().cloned().collect();
    for name in hoisted_names(body) {
        candidates.insert(name);
    }
    let children = child_funcdefs(body);
    let mut child_free: HashSet<String> = HashSet::new();
    for child in &children {
        child_free.extend(free_names(&child.params.binding_names(), child.body));
    }
    let funcnames: HashSet<&str> = children.iter().map(|child| child.name).collect();
    candidates
        .into_iter()
        .filter(|name| funcnames.contains(name.as_str()) || child_free.contains(name))
        .collect()
}

/// How one function's frame binds names, decided identically by codegen and the
/// interpreter so both engines share every capture.
#[derive(Debug, PartialEq)]
pub struct CaptureLayout {
    /// The value parameters the frame binds: `self` (methods only), each
    /// parameter, then the variadic.
    pub binding: Vec<String>,
    /// Names taken from the enclosing frame's cells, sorted: the order closure
    /// values carry them in.
    pub captures: Vec<String>,
    /// Every name that is a shared cell in this frame: its captures, its nested
    /// function names, and the locals a nested closure captures.
    pub cell_names: HashSet<String>,
}

/// The [`CaptureLayout`] of a function with `params` and `body`, defined in a
/// frame whose cells are `enclosing_cells`. A method binds `self` first.
pub fn capture_layout(
    params: &Params,
    is_method: bool,
    body: &[Stmt],
    enclosing_cells: &HashSet<String>,
) -> CaptureLayout {
    let mut binding = Vec::new();
    if is_method {
        binding.push("self".to_string());
    }
    binding.extend(params.binding_names());

    let mut captures: Vec<String> = free_names(&binding, body)
        .into_iter()
        .filter(|name| enclosing_cells.contains(name))
        .collect();
    captures.sort();

    let mut cell_names = celled_locals(&binding, body);
    cell_names.extend(captures.iter().cloned());
    CaptureLayout {
        binding,
        captures,
        cell_names,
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
