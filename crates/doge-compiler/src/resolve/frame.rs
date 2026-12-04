//! One function's frame: which names it binds, which it captures from the
//! frames around it, and which must be shared cells because a nested function
//! captures them.

use std::collections::{HashMap, HashSet};

use crate::ast::{
    child_exprs, child_funcdefs, hoisted_names, push_unique, Expr, FrameLayout, Res, Stmt,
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
        body: &[Stmt],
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
        for name in hoisted_names(body) {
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

    /// Whether the frame binds `name` itself rather than capturing it.
    pub(super) fn owns(&self, name: &str) -> bool {
        self.slots.get(name).is_some_and(|(_, own)| *own)
    }
}

/// The names a function body references but does not bind: what it needs from
/// an enclosing frame, or globals and builtins.
pub(super) fn free_names(binding: &[String], body: &[Stmt]) -> HashSet<String> {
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

/// The top-level names a function defined inside a top-level loop or handler
/// captures from it: each pass of a loop binds its variables and the names its
/// body declares afresh, and a handler its error's name, so such a function
/// keeps the binding of the pass it was defined in. Those globals hold cells.
pub(super) fn celled_globals(stmts: &[Stmt]) -> HashSet<String> {
    let mut out = HashSet::new();
    scan_regions(stmts, &mut Vec::new(), &mut out);
    out
}

fn scan_regions(stmts: &[Stmt], regions: &mut Vec<Vec<String>>, out: &mut HashSet<String>) {
    for stmt in stmts {
        match stmt {
            Stmt::FuncDef {
                name, params, body, ..
            } => {
                if !regions.is_empty() {
                    let free = free_names(&params.binding_names(), body);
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
    let mut out = Vec::new();
    collect_declared(body, &mut out);
    out
}

fn collect_declared(stmts: &[Stmt], out: &mut Vec<String>) {
    for stmt in stmts {
        match stmt {
            Stmt::Decl { names, rest, .. } => {
                for name in names.iter().chain(rest) {
                    push_unique(out, name);
                }
            }
            Stmt::FuncDef { name, .. } => push_unique(out, name),
            _ => {}
        }
        crate::ast::for_each_child_block(stmt, &mut |block| collect_declared(block, out));
    }
}
