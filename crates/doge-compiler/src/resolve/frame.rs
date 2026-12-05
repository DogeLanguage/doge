//! One function's frame: which names it binds, which it captures from the
//! frames around it, and which must be shared cells because a nested function
//! captures them.

use std::collections::{HashMap, HashSet};

use crate::ast::{
    child_exprs, child_funcdefs, comprehension_exprs, comprehension_names, hoisted_names,
    CompClause, CompKind, Expr, FrameLayout, FuncDefRef, Res, Stmt, UniqueNames,
};
use crate::token::Span;

/// A function frame while its body is resolved.
pub(super) struct Frame {
    /// The function's span: whose usage its names count toward.
    pub(super) span: Span,
    /// Every name the frame reaches, with whether it binds the name itself
    /// (`true`) or captured it.
    slots: HashMap<String, (Res, bool)>,
    /// The names that are cells here, which a nested function may capture.
    cells: HashSet<String>,
    /// The names the frame binds only as a loop variable or a caught error's
    /// name, which exist only inside their loop or handler.
    block_only: HashSet<String>,
    pub(super) layout: FrameLayout,
}

impl Frame {
    /// The frame of a function binding `binding` (`self`, parameters, variadic)
    /// with `body`. `capture` says where the code around the function holds a
    /// name it may capture: a cell of an enclosing frame, or a global cell of a
    /// top-level loop the function is defined in. `itself` is the function's own
    /// name when the function is a closure, which its body then reaches as a
    /// name of its own frame.
    pub(super) fn new(
        span: Span,
        binding: &[String],
        body: Body,
        capture: &dyn Fn(&str) -> Option<Res>,
        itself: Option<&str>,
    ) -> Frame {
        let free = free_names(binding, body);
        let itself = itself.filter(|name| free.contains(*name));
        let mut own: Vec<String> = binding.to_vec();
        own.extend(itself.map(str::to_string));
        let mut captures: Vec<(String, Res)> = free
            .iter()
            .filter(|name| Some(name.as_str()) != itself)
            .filter_map(|name| Some((name.clone(), capture(name)?)))
            .collect();
        captures.sort_by(|a, b| a.0.cmp(&b.0));
        let mut cells = celled_locals(&own, body);
        cells.extend(captures.iter().map(|(name, _)| name.clone()));

        let mut frame = Frame {
            span,
            slots: HashMap::new(),
            cells,
            block_only: body.block_only(&own),
            layout: FrameLayout::default(),
        };
        for (name, at) in captures {
            frame.slot(&name, false);
            frame.layout.captures.push((name, at));
        }
        for name in binding {
            let res = frame.res(name).unwrap_or_else(|| frame.slot(name, true));
            frame.layout.params.push(res);
        }
        if let Some(name) = itself {
            frame.layout.itself = frame.slot(name, true);
        }
        for name in body.locals() {
            if frame.res(&name).is_none() {
                let res = frame.slot(&name, true);
                frame.layout.locals.push((name, res));
            }
        }
        frame
    }

    /// Where an enclosing function's frame holds `name` for a function nested
    /// in it to capture: one of its cells.
    pub(super) fn capturable(&self, name: &str) -> Option<Res> {
        if self.cells.contains(name) {
            self.res(name)
        } else {
            None
        }
    }

    /// Give `name` the next cell or plain slot.
    fn slot(&mut self, name: &str, own: bool) -> Res {
        let res = if self.cells.contains(name) {
            self.layout.cells += 1;
            Res::Cell(self.layout.cells - 1)
        } else {
            self.layout.values += 1;
            Res::Local(self.layout.values - 1)
        };
        self.slots.insert(name.to_string(), (res, own));
        res
    }

    pub(super) fn res(&self, name: &str) -> Option<Res> {
        self.slots.get(name).map(|(res, _)| *res)
    }

    /// Whether the frame binds `name` only as a loop variable or a caught
    /// error's name.
    pub(super) fn block_only(&self, name: &str) -> bool {
        self.block_only.contains(name)
    }

    /// Whether the frame binds `name` itself rather than capturing it.
    pub(super) fn owns(&self, name: &str) -> bool {
        self.slots.get(name).is_some_and(|(_, own)| *own)
    }
}

/// What a frame runs: a function's statements, a lambda's expression, or a
/// comprehension's clauses and items, its first iterable left out (that one is
/// evaluated around the comprehension).
#[derive(Clone, Copy)]
pub(super) enum Body<'a> {
    Stmts(&'a [Stmt]),
    Expr(&'a Expr),
    Comprehension(&'a CompKind, &'a [CompClause]),
}

impl<'a> Body<'a> {
    /// The expressions the frame evaluates itself, crossing blocks but not
    /// another function's body.
    fn exprs(self) -> Vec<&'a Expr> {
        match self {
            Body::Stmts(stmts) => {
                let mut out = Vec::new();
                stmt_exprs(stmts, &mut out);
                out
            }
            Body::Expr(expr) => vec![expr],
            Body::Comprehension(kind, clauses) => {
                comprehension_exprs(kind, clauses).skip(1).collect()
            }
        }
    }

    /// The names the frame binds besides its parameters, in first-seen order.
    fn locals(self) -> Vec<String> {
        match self {
            Body::Stmts(stmts) => hoisted_names(stmts),
            Body::Expr(_) => Vec::new(),
            Body::Comprehension(_, clauses) => comprehension_names(clauses),
        }
    }

    /// The names the frame binds only as a loop variable or a caught error's
    /// name, never with `such`, `so`, a definition, or one of `own`.
    fn block_only(self, own: &[String]) -> HashSet<String> {
        let Body::Stmts(stmts) = self else {
            return HashSet::new();
        };
        let plain = super::plain_names(stmts);
        hoisted_names(stmts)
            .into_iter()
            .filter(|name| !plain.contains(name) && !own.contains(name))
            .collect()
    }

    fn funcdefs(self) -> Vec<FuncDefRef<'a>> {
        match self {
            Body::Stmts(stmts) => child_funcdefs(stmts),
            Body::Expr(_) | Body::Comprehension(..) => Vec::new(),
        }
    }
}

fn stmt_exprs<'a>(stmts: &'a [Stmt], out: &mut Vec<&'a Expr>) {
    for stmt in stmts {
        if matches!(stmt, Stmt::FuncDef { .. } | Stmt::ObjDef { .. }) {
            continue;
        }
        crate::ast::for_each_stmt_expr(stmt, &mut |expr| out.push(expr));
        crate::ast::for_each_child_block(stmt, &mut |block| stmt_exprs(block, out));
    }
}

/// The names a frame's code references but does not bind: what it needs from
/// an enclosing frame, or globals and builtins.
pub(super) fn free_names(binding: &[String], body: Body) -> HashSet<String> {
    let mut used = HashSet::new();
    for expr in body.exprs() {
        expr_idents(expr, &mut used);
    }
    for child in body.funcdefs() {
        used.extend(free_names(
            &child.params.binding_names(),
            Body::Stmts(child.body),
        ));
    }
    for name in binding.iter().cloned().chain(body.locals()) {
        used.remove(&name);
    }
    used
}

/// The subset of a frame's own names that must be cells: every nested-function
/// name, plus any name a nested function, lambda, or comprehension references
/// freely.
fn celled_locals(binding: &[String], body: Body) -> HashSet<String> {
    let children = body.funcdefs();
    let mut wanted: HashSet<String> = children.iter().map(|c| c.name.to_string()).collect();
    for child in &children {
        wanted.extend(free_names(
            &child.params.binding_names(),
            Body::Stmts(child.body),
        ));
    }
    for expr in body.exprs() {
        scopes_free(expr, false, &mut wanted);
    }
    binding
        .iter()
        .cloned()
        .chain(body.locals())
        .filter(|name| wanted.contains(name))
        .collect()
}

/// Every identifier an expression reads, the free names of the lambdas and
/// comprehensions in it included (attribute names are not variables).
fn expr_idents(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Ident { name, .. } => {
            out.insert(name.clone());
        }
        Expr::SuperCall { .. } => {
            out.insert("self".to_string());
            for child in child_exprs(expr) {
                expr_idents(child, out);
            }
        }
        Expr::Lambda { params, body, .. } => {
            out.extend(free_names(&params.binding_names(), Body::Expr(body)));
        }
        Expr::Comprehension { kind, clauses, .. } => {
            if let Some(CompClause::For(head)) = clauses.first() {
                expr_idents(&head.iter, out);
            }
            out.extend(free_names(&[], Body::Comprehension(kind, clauses)));
        }
        _ => {
            for child in child_exprs(expr) {
                expr_idents(child, out);
            }
        }
    }
}

/// The names the lambdas and comprehensions in `expr` read from the frame
/// around them: all of them, or with `deferred` only those a lambda reads,
/// which outlive the code around them. A comprehension's first iterable is
/// that frame's own code.
fn scopes_free(expr: &Expr, deferred: bool, out: &mut HashSet<String>) {
    match expr {
        Expr::Lambda { params, body, .. } => {
            out.extend(free_names(&params.binding_names(), Body::Expr(body)));
        }
        Expr::Comprehension { kind, clauses, .. } => {
            if let Some(CompClause::For(head)) = clauses.first() {
                scopes_free(&head.iter, deferred, out);
            }
            let body = Body::Comprehension(kind, clauses);
            if !deferred {
                out.extend(free_names(&[], body));
                return;
            }
            let mut inner = HashSet::new();
            for part in body.exprs() {
                scopes_free(part, true, &mut inner);
            }
            let own = body.locals();
            out.extend(inner.into_iter().filter(|name| !own.contains(name)));
        }
        _ => {
            for child in child_exprs(expr) {
                scopes_free(child, deferred, out);
            }
        }
    }
}

/// The top-level names a function or lambda made inside a top-level loop or
/// handler captures from it: each pass of a loop binds its variables and the
/// names its body declares afresh, and a handler its error's name, so such a
/// function keeps the binding of the pass it was made in. Those globals hold
/// cells.
pub(super) fn celled_globals(stmts: &[Stmt]) -> HashSet<String> {
    let mut out = HashSet::new();
    scan_regions(stmts, &mut Vec::new(), &mut out);
    out
}

fn scan_regions(stmts: &[Stmt], regions: &mut Vec<Vec<String>>, out: &mut HashSet<String>) {
    for stmt in stmts {
        if !regions.is_empty() {
            let mut kept = HashSet::new();
            crate::ast::for_each_stmt_expr(stmt, &mut |expr| scopes_free(expr, true, &mut kept));
            out.extend(
                kept.into_iter()
                    .filter(|used| regions.iter().any(|region| region.contains(used))),
            );
        }
        match stmt {
            Stmt::FuncDef {
                name, params, body, ..
            } => {
                if !regions.is_empty() {
                    let free = free_names(&params.binding_names(), Body::Stmts(body));
                    out.extend(free.into_iter().filter(|used| {
                        used != name && regions.iter().any(|region| region.contains(used))
                    }));
                }
            }
            Stmt::For {
                vars, rest, body, ..
            } => {
                let mut region: Vec<String> = vars.iter().chain(rest).cloned().collect();
                region.extend(hoisted_names(body));
                regions.push(region);
                scan_regions(body, regions, out);
                regions.pop();
            }
            Stmt::While { body, .. } => {
                regions.push(hoisted_names(body));
                scan_regions(body, regions, out);
                regions.pop();
            }
            Stmt::Try {
                body,
                catch,
                cleanup,
                ..
            } => {
                scan_regions(body, regions, out);
                if let Some(catch) = catch {
                    regions.push(catch.name.iter().cloned().collect());
                    scan_regions(&catch.body, regions, out);
                    regions.pop();
                }
                if let Some(cleanup) = cleanup {
                    scan_regions(cleanup, regions, out);
                }
            }
            other => crate::ast::for_each_child_block(other, &mut |block| {
                scan_regions(block, regions, out)
            }),
        }
    }
}

/// The names a loop body declares with `such` or as a nested function,
/// crossing blocks but not function bodies: what each pass binds afresh.
pub(super) fn declared_in(body: &[Stmt]) -> Vec<String> {
    let mut out = UniqueNames::default();
    collect_declared(body, &mut out);
    out.into_vec()
}

fn collect_declared(stmts: &[Stmt], out: &mut UniqueNames) {
    for stmt in stmts {
        match stmt {
            Stmt::Decl { names, rest, .. } => {
                for name in names.iter().chain(rest) {
                    out.push(name);
                }
            }
            Stmt::FuncDef { name, .. } => out.push(name),
            _ => {}
        }
        crate::ast::for_each_child_block(stmt, &mut |block| collect_declared(block, out));
    }
}
