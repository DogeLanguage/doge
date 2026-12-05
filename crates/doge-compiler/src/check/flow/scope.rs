//! One scope the flow check walks: what it binds, where, and what its nested
//! functions reach.

use super::super::*;
use crate::ast::{child_funcdefs, stmt_bindings, FrameLayout};

/// One scope being checked.
pub(super) struct Scope {
    /// The names the scope binds itself, which it must set before reading.
    pub(super) own: HashSet<String>,
    /// Each `so` constant the scope binds, at its first `so`.
    pub(super) consts: HashMap<String, Span>,
    /// Constants of earlier REPL snippets, which only reassignment breaks.
    pub(super) inherited: HashSet<String>,
    /// The names its parameters, `such`, `so`, and definitions bind, at their
    /// first binding: names a loop variable may not reuse.
    pub(super) plain: HashMap<String, Span>,
    /// Each nested function, with the scope's names its captures reach (other
    /// nested functions' included).
    pub(super) nested: HashMap<String, Vec<String>>,
    /// Where each name is first bound.
    pub(super) first: HashMap<String, Span>,
    /// The loop variables and error names around the walk, innermost last.
    pub(super) active: Vec<(String, Span)>,
    pub(super) top: bool,
}

impl Scope {
    pub(super) fn new(own: HashSet<String>, body: &[Stmt], top: bool) -> Scope {
        let mut scope = Scope {
            own,
            consts: HashMap::new(),
            inherited: HashSet::new(),
            plain: HashMap::new(),
            nested: HashMap::new(),
            first: HashMap::new(),
            active: Vec::new(),
            top,
        };
        scope.scan(body);
        scope
    }

    /// Record where `body` binds each name, crossing blocks but not functions.
    fn scan(&mut self, body: &[Stmt]) {
        for stmt in body {
            for (name, span) in stmt_bindings(stmt) {
                self.first.entry(name.to_string()).or_insert(span);
                if !matches!(stmt, Stmt::For { .. } | Stmt::Try { .. }) {
                    self.plain.entry(name.to_string()).or_insert(span);
                }
            }
            match stmt {
                Stmt::ConstDecl { name, span, .. } => {
                    self.consts.entry(name.clone()).or_insert(*span);
                }
                Stmt::FuncDef { name, span, .. }
                | Stmt::ObjDef { name, span, .. }
                | Stmt::Import {
                    module: name, span, ..
                } => {
                    self.first.entry(name.clone()).or_insert(*span);
                    self.plain.entry(name.clone()).or_insert(*span);
                }
                _ => {}
            }
            for_each_child_block(stmt, &mut |block| self.scan(block));
        }
    }

    /// A function scope: its parameters (and `self`) and its own name are set
    /// on entry, and each nested function reaches what it captures.
    pub(super) fn function(
        binding: &[(String, Span)],
        itself: Option<&str>,
        body: &[Stmt],
        frame: &FrameLayout,
    ) -> Scope {
        let mut own: HashSet<String> = binding.iter().map(|(name, _)| name.clone()).collect();
        own.extend(frame.locals.iter().map(|(name, _)| name.clone()));
        own.extend(itself.map(str::to_string));
        let mut scope = Scope::new(own, body, false);
        for (name, span) in binding {
            scope.first.insert(name.clone(), *span);
            scope.plain.insert(name.clone(), *span);
        }
        let children = child_funcdefs(body);
        let mut nested: HashMap<String, Vec<String>> = children
            .iter()
            .map(|child| {
                let reached = child
                    .frame
                    .captures
                    .iter()
                    .map(|(name, _)| name.clone())
                    .filter(|name| scope.own.contains(name))
                    .filter(|name| declared_before(&scope, name, child.span))
                    .collect();
                (child.name.to_string(), reached)
            })
            .collect();
        loop {
            let mut grown = false;
            for child in &children {
                let mut reached = nested[child.name].clone();
                for other in nested[child.name].iter() {
                    for name in nested.get(other).into_iter().flatten() {
                        if !reached.contains(name) {
                            reached.push(name.clone());
                        }
                    }
                }
                if reached.len() > nested[child.name].len() {
                    nested.insert(child.name.to_string(), reached);
                    grown = true;
                }
            }
            if !grown {
                break;
            }
        }
        scope.nested = nested;
        scope
    }
}

/// Whether `name` is bound before a nested function defined at `def` reads it.
/// A name bound only after is already an unknown name inside that function
/// (E0301), so its callers are not told again that it might not be set.
fn declared_before(scope: &Scope, name: &str, def: Span) -> bool {
    scope
        .first
        .get(name)
        .is_none_or(|first| first.start < def.start)
}
