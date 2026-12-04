//! One function's frame: which names it binds, which it captures from the
//! frames around it, and which must be shared cells because a nested function
//! captures them.

use std::collections::{HashMap, HashSet};

use crate::ast::{child_exprs, child_funcdefs, hoisted_names, Expr, FrameLayout, Res, Stmt};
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
    pub(super) layout: FrameLayout,
}

impl Frame {
    /// The frame of a function binding `binding` (`self`, parameters, variadic)
    /// with `body`, nested in `enclosing` (none for a top-level function, a
    /// method, or a function in a top-level block, which capture nothing).
    pub(super) fn new(
        span: Span,
        binding: &[String],
        body: &[Stmt],
        enclosing: Option<&Frame>,
    ) -> Frame {
        let mut captures: Vec<String> = match enclosing {
            Some(outer) => free_names(binding, body)
                .into_iter()
                .filter(|name| outer.cells.contains(name))
                .collect(),
            None => Vec::new(),
        };
        captures.sort();
        let mut cells = celled_locals(binding, body);
        cells.extend(captures.iter().cloned());

        let mut frame = Frame {
            span,
            slots: HashMap::new(),
            cells,
            layout: FrameLayout::default(),
        };
        for name in &captures {
            let at = enclosing
                .and_then(|outer| outer.res(name))
                .expect("compiler bug: a capture is a cell of the enclosing frame");
            frame.slot(name, false);
            frame.layout.captures.push((name.clone(), at));
        }
        for name in binding {
            let res = frame.res(name).unwrap_or_else(|| frame.slot(name, true));
            frame.layout.params.push(res);
        }
        for name in hoisted_names(body) {
            if frame.res(&name).is_none() {
                let res = frame.slot(&name, true);
                frame.layout.locals.push((name, res));
            }
        }
        frame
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

    /// Whether the frame binds `name` itself rather than capturing it.
    pub(super) fn owns(&self, name: &str) -> bool {
        self.slots.get(name).is_some_and(|(_, own)| *own)
    }
}

/// The names a function body references but does not bind: what it needs from
/// an enclosing frame, or globals and builtins.
fn free_names(binding: &[String], body: &[Stmt]) -> HashSet<String> {
    let mut used = HashSet::new();
    collect_used(body, &mut used);
    for name in binding.iter().cloned().chain(hoisted_names(body)) {
        used.remove(&name);
    }
    used
}

/// The subset of a frame's own names that must be cells: every nested-function
/// name, plus any name a nested function references freely.
fn celled_locals(binding: &[String], body: &[Stmt]) -> HashSet<String> {
    let children = child_funcdefs(body);
    let mut wanted: HashSet<String> = children.iter().map(|c| c.name.to_string()).collect();
    for child in &children {
        wanted.extend(free_names(&child.params.binding_names(), child.body));
    }
    binding
        .iter()
        .cloned()
        .chain(hoisted_names(body))
        .filter(|name| wanted.contains(name))
        .collect()
}

/// Names referenced in a body, plus the free names of every nested function it
/// contains (which the enclosing frame must supply).
fn collect_used(stmts: &[Stmt], used: &mut HashSet<String>) {
    for stmt in stmts {
        if let Stmt::FuncDef { params, body, .. } = stmt {
            used.extend(free_names(&params.binding_names(), body));
            continue;
        }
        if let Stmt::ObjDef { .. } = stmt {
            continue;
        }
        crate::ast::for_each_stmt_expr(stmt, &mut |expr| expr_idents(expr, used));
        crate::ast::for_each_child_block(stmt, &mut |block| collect_used(block, used));
    }
}

/// Every identifier in an expression (attribute names are not variables).
fn expr_idents(expr: &Expr, out: &mut HashSet<String>) {
    if let Expr::Ident { name, .. } = expr {
        out.insert(name.clone());
    }
    for child in child_exprs(expr) {
        expr_idents(child, out);
    }
}
