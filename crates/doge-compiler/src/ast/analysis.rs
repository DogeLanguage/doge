//! Queries over the tree that several passes share: the expressions a node
//! holds, the functions a body defines, and the shapes both engines special-case.

use std::collections::{BTreeSet, HashSet};

use super::{
    for_each_child_block, BinOp, Catch, CompClause, CompKind, Expr, FrameLayout, InterpPart,
    Params, Res, Span, Stmt,
};

/// Whether evaluating `expr` calls anything: a function, method, constructor,
/// or `super` method, any of which can run user code. Making a lambda runs
/// none of its body.
pub fn contains_call(expr: &Expr) -> bool {
    match expr {
        Expr::Call { .. } | Expr::SuperCall { .. } => true,
        Expr::Lambda { .. } => false,
        _ => child_exprs(expr).into_iter().any(contains_call),
    }
}

/// The expressions directly inside `expr`, in evaluation order. A lambda's body
/// is one of them, though it runs only when the lambda is called.
pub(crate) fn child_exprs(expr: &Expr) -> Vec<&Expr> {
    match expr {
        Expr::Lambda { body, .. } => vec![body],
        Expr::Comprehension { kind, clauses, .. } => comprehension_exprs(kind, clauses).collect(),
        Expr::Spread { expr, .. } => vec![expr],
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
        Expr::SuperCall { args, kwargs, .. } => args
            .iter()
            .chain(kwargs.iter().map(|(_, value)| value))
            .collect(),
        Expr::StrInterp { parts, .. } => parts
            .iter()
            .filter_map(|part| match part {
                InterpPart::Expr(hole, _) => Some(hole),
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

/// A comprehension's expressions in evaluation order: each clause's iterable or
/// filter, then what it builds from each item.
pub(crate) fn comprehension_exprs<'a>(
    kind: &'a CompKind,
    clauses: &'a [CompClause],
) -> impl Iterator<Item = &'a Expr> {
    clauses
        .iter()
        .map(|clause| match clause {
            CompClause::For(head) => &head.iter,
            CompClause::If(cond) => cond,
        })
        .chain(kind.exprs())
}

/// Every name a comprehension's `for` clauses bind, each once, in order.
pub(crate) fn comprehension_names(clauses: &[CompClause]) -> Vec<String> {
    let mut out = UniqueNames::default();
    for clause in clauses {
        if let CompClause::For(head) = clause {
            for name in head.names() {
                out.push(name);
            }
        }
    }
    out.into_vec()
}

/// Call `f` with every expression in `stmts`, outermost first: the statements'
/// own, those in their blocks and in every function and method body, and the
/// expressions inside each, lambda bodies and comprehensions included.
pub fn for_each_expr<'a>(stmts: &'a [Stmt], f: &mut impl FnMut(&'a Expr)) {
    fn visit<'a>(expr: &'a Expr, f: &mut impl FnMut(&'a Expr)) {
        f(expr);
        for child in child_exprs(expr) {
            visit(child, f);
        }
    }
    for stmt in stmts {
        for_each_stmt_expr(stmt, &mut |expr| visit(expr, f));
        for_each_child_block(stmt, &mut |block| for_each_expr(block, f));
        match stmt {
            Stmt::FuncDef { body, .. } => for_each_expr(body, f),
            Stmt::ObjDef { methods, .. } => for_each_expr(methods, f),
            _ => {}
        }
    }
}

/// A borrowed view of one `much params: body` lambda.
#[derive(Clone, Copy)]
pub struct LambdaRef<'a> {
    pub params: &'a Params,
    pub body: &'a Expr,
    pub span: Span,
    pub frame: &'a FrameLayout,
}

impl LambdaRef<'_> {
    /// The name its function values show and its stack frames carry:
    /// `much (line 4)` in the main script, and `much (utils.doge line 4)` in a
    /// `module`, named by its shown path.
    pub fn label(&self, module: Option<&str>) -> String {
        match module {
            Some(path) => format!("much ({path} line {})", self.span.line),
            None => format!("much (line {})", self.span.line),
        }
    }

    /// Its body as a function body: one `return` of the expression.
    pub fn body_stmts(&self) -> Vec<Stmt> {
        vec![Stmt::Return {
            expr: Some(self.body.clone()),
            span: self.body.span(),
        }]
    }
}

/// Every lambda in `stmts`, at any depth, outermost first.
pub fn lambdas(stmts: &[Stmt]) -> Vec<LambdaRef<'_>> {
    let mut out = Vec::new();
    for_each_expr(stmts, &mut |expr| {
        if let Expr::Lambda {
            params,
            body,
            span,
            frame,
        } = expr
        {
            out.push(LambdaRef {
                params,
                body,
                span: *span,
                frame,
            });
        }
    });
    out
}

/// Every name a function body, nested functions included, uses from its file's
/// top level: a global, a top-level function, an object, or a module.
pub fn top_level_uses(body: &[Stmt]) -> BTreeSet<&str> {
    fn expr<'a>(e: &'a Expr, out: &mut BTreeSet<&'a str>) {
        if let Expr::Ident { name, res, .. } = e {
            if matches!(
                res,
                Res::Global(_) | Res::GlobalCell(_) | Res::Function(_) | Res::Class | Res::Module
            ) {
                out.insert(name);
            }
        }
        child_exprs(e)
            .into_iter()
            .for_each(|child| expr(child, out));
    }
    fn block<'a>(stmts: &'a [Stmt], out: &mut BTreeSet<&'a str>) {
        for stmt in stmts {
            for_each_stmt_expr(stmt, &mut |e| expr(e, out));
            for_each_child_block(stmt, &mut |body| block(body, out));
            if let Stmt::FuncDef { body, .. } = stmt {
                block(body, out);
            }
        }
    }
    let mut out = BTreeSet::new();
    block(body, &mut out);
    out
}

/// Call `f` with each expression `stmt` holds itself, in evaluation order: not
/// the ones in its blocks or in a nested function's or method's body (a class's
/// constants are its own). The match has no wildcard so a new
/// expression-holding statement cannot be missed.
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
        Stmt::ObjDef { consts, .. } => {
            for constant in consts {
                for_each_stmt_expr(constant, f);
            }
        }
        Stmt::Import { .. }
        | Stmt::Try { .. }
        | Stmt::Bork { .. }
        | Stmt::Continue { .. }
        | Stmt::FuncDef { .. } => {}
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

/// Every bound name in one scope (`such`/`so` declarations, `for` loop
/// variables, `oh no` error names, nested function definitions) in first-seen
/// order, each once. These become the scope's `Env` fields or hoisted locals.
/// A nested function's own body is not descended into.
pub fn hoisted_names(stmts: &[Stmt]) -> Vec<String> {
    let mut names = UniqueNames::default();
    collect_hoisted(stmts, &mut names);
    names.into_vec()
}

/// The top-level hoisted names for `Env` fields: like [`hoisted_names`] but a
/// direct top-level `such name:` / `many Name:` is a static definition, not an
/// `Env` field, so those direct definitions are skipped (a function nested inside
/// a top-level `if`/`for` block is still a closure and does get a field).
pub(crate) fn toplevel_hoisted(stmts: &[Stmt]) -> Vec<String> {
    let mut names = UniqueNames::default();
    for stmt in stmts {
        if matches!(stmt, Stmt::FuncDef { .. } | Stmt::ObjDef { .. }) {
            continue;
        }
        collect_hoisted(std::slice::from_ref(stmt), &mut names);
    }
    names.into_vec()
}

fn collect_hoisted(stmts: &[Stmt], names: &mut UniqueNames) {
    for stmt in stmts {
        match stmt {
            // A nested function binds its name in this scope; its body is its own.
            Stmt::ConstDecl { name, .. } | Stmt::FuncDef { name, .. } => names.push(name),
            Stmt::Decl {
                names: decl_names,
                rest,
                ..
            } => {
                for name in decl_names {
                    names.push(name);
                }
                if let Some(rest) = rest {
                    names.push(rest);
                }
            }
            Stmt::For { vars, rest, .. } => {
                for var in vars {
                    names.push(var);
                }
                if let Some(rest) = rest {
                    names.push(rest);
                }
            }
            Stmt::Try {
                catch: Some(Catch {
                    name: Some(name), ..
                }),
                ..
            } => names.push(name),
            _ => {}
        }
        for_each_child_block(stmt, &mut |body| collect_hoisted(body, names));
    }
}

/// The variable names one statement binds itself, each with where it is
/// written: not its blocks' bindings, and not a function, object, or import.
pub(crate) fn stmt_bindings(stmt: &Stmt) -> Vec<(&str, Span)> {
    match stmt {
        Stmt::ConstDecl { name, span, .. } => vec![(name, *span)],
        Stmt::Decl {
            names,
            rest,
            name_spans,
            ..
        } => names
            .iter()
            .chain(rest)
            .map(String::as_str)
            .zip(name_spans.iter().copied())
            .collect(),
        Stmt::For {
            vars,
            rest,
            var_spans,
            ..
        } => vars
            .iter()
            .chain(rest)
            .map(String::as_str)
            .zip(var_spans.iter().copied())
            .collect(),
        Stmt::Try {
            catch:
                Some(Catch {
                    name: Some(name),
                    span,
                    ..
                }),
            ..
        } => vec![(name, *span)],
        _ => Vec::new(),
    }
}

/// Names in first-seen order, each once, in time linear in how many are pushed.
#[derive(Default)]
pub(crate) struct UniqueNames {
    order: Vec<String>,
    seen: HashSet<String>,
}

impl UniqueNames {
    pub(crate) fn push(&mut self, name: &str) {
        if self.seen.insert(name.to_string()) {
            self.order.push(name.to_string());
        }
    }

    pub(crate) fn into_vec(self) -> Vec<String> {
        self.order
    }
}
