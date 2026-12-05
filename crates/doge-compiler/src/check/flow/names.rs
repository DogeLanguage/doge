//! What the flow check reports about names: reads before they are set,
//! clashing bindings, and constants.

use super::super::*;
use super::{Binder, Flow, Inner, Scope, State};
use crate::ast::{child_exprs, comprehension_names, FrameLayout, Res};

impl Flow<'_, '_> {
    /// A loop variable or error name may not reuse a name its scope binds
    /// otherwise, or one of the loops around it.
    pub(super) fn scoped_name(&mut self, name: &str, span: Span) {
        let scope = self.scope();
        let clash = scope
            .plain
            .get(name)
            .copied()
            .map(|first| (first, scope.consts.contains_key(name)))
            .or_else(|| {
                scope
                    .active
                    .iter()
                    .find(|(active, _)| active == name)
                    .map(|(_, first)| (*first, false))
            });
        let Some((first, constant)) = clash else {
            return;
        };
        let checker = self.checker;
        let diag = if constant {
            checker
                .diag(
                    codes::CONST_REASSIGN,
                    span,
                    format!("cannot rebind so {name}: it is a constant"),
                )
                .with_label(checker.lines, first, "declared here")
                .with_hint(format!("pick another name for this {name}"))
        } else {
            let (message, label) = if first.start < span.start {
                ("already names another variable here", "first declared here")
            } else {
                (
                    "also names a variable this scope declares later",
                    "declared here",
                )
            };
            checker
                .diag(codes::DUPLICATE_NAME, span, format!("{name} {message}"))
                .with_label(checker.lines, first, label)
                .with_hint(
                    "a loop variable or caught error's name needs a name of its own: rename it",
                )
        };
        self.found.push(diag);
    }

    /// `name`, bound at `at` by `binder`; `drop_such` covers `such name` when
    /// dropping `such` would make the line a reassignment. The later of two
    /// clashing bindings is the one reported.
    pub(super) fn bind(
        &mut self,
        name: &str,
        (at, drop_such): (Span, Option<Span>),
        binder: Binder,
        state: &mut State,
    ) {
        if state.live {
            let diag = self.rebinding(name, (at, drop_such), binder, state);
            self.found.extend(diag);
        }
        state.declared.insert(name.to_string());
        state.set.insert(name.to_string());
    }

    fn rebinding(
        &self,
        name: &str,
        (at, drop_such): (Span, Option<Span>),
        binder: Binder,
        state: &State,
    ) -> Option<Diagnostic> {
        let checker = self.checker;
        let scope = self.scope();
        let first = scope.first.get(name).copied().unwrap_or(at);
        let so = scope.consts.get(name).copied();
        let declared = state.declared.contains(name);
        match binder {
            Binder::Such => {
                if let Some(so) = so.filter(|so| so.start < at.start) {
                    return Some(
                        checker
                            .diag(
                                codes::CONST_REASSIGN,
                                at,
                                format!("cannot rebind so {name}: it is a constant"),
                            )
                            .with_label(checker.lines, so, "declared here")
                            .with_hint(format!("pick a new name, or declare {name} with such")),
                    );
                }
                if !declared {
                    return None;
                }
                let diag = checker
                    .diag(
                        codes::DUPLICATE_NAME,
                        at,
                        format!("{name} is already declared"),
                    )
                    .with_label(checker.lines, first, "first declared here");
                let message = format!("to change it, drop such: {name} = …");
                Some(match drop_such {
                    Some(span) => diag.with_suggestion(checker.lines, span, name, message),
                    None => diag.with_hint(message),
                })
            }
            Binder::So if !declared => None,
            Binder::So if so.is_some_and(|so| so.start < at.start) => Some(
                checker
                    .diag(
                        codes::CONST_REASSIGN,
                        at,
                        format!("so {name} is already a constant"),
                    )
                    .with_label(checker.lines, first, "first declared here")
                    .with_hint("a constant is bound once: pick another name for this one"),
            ),
            Binder::So => Some(
                checker
                    .diag(
                        codes::DUPLICATE_NAME,
                        at,
                        format!("{name} is already declared, so it cannot become a constant"),
                    )
                    .with_label(checker.lines, first, "first declared here")
                    .with_hint("pick another name for the constant"),
            ),
        }
    }

    /// The assignment `name = …` in the statement `whole`.
    pub(super) fn assign(&mut self, name: &str, whole: Span, res: Res, state: &mut State) {
        if self.constant(name, res) {
            let diag = self
                .checker
                .diag(
                    codes::CONST_REASSIGN,
                    whole,
                    format!("cannot reassign so {name}: it is a constant"),
                )
                .with_hint(format!("pick a new name, or declare {name} with such"));
            self.found.push(diag);
        }
        if self.owns(name, res) {
            state.set.insert(name.to_string());
        }
    }

    /// Whether `name`, resolved to `res` here, is a `so` constant of the scope
    /// that binds it.
    fn constant(&self, name: &str, res: Res) -> bool {
        let is_const =
            |scope: &Scope| scope.consts.contains_key(name) || scope.inherited.contains(name);
        match res {
            Res::Global(_) | Res::GlobalCell(_) | Res::Unresolved => {
                self.scopes.first().is_some_and(is_const)
            }
            Res::Local(_) | Res::Cell(_) => self
                .scopes
                .iter()
                .rev()
                .find(|scope| !scope.top && scope.own.contains(name))
                .is_some_and(is_const),
            _ => false,
        }
    }

    /// Whether `name`, resolved to `res`, is one of the innermost scope's own
    /// names.
    fn owns(&self, name: &str, res: Res) -> bool {
        let scope = self.scope();
        let kind = if scope.top {
            matches!(res, Res::Global(_) | Res::GlobalCell(_))
        } else {
            res.is_frame()
        };
        kind && scope.own.contains(name)
    }

    /// Every name `expr` reads. A lambda captures the scope's names where it is
    /// made, so they must be set there; a comprehension reads them as it runs.
    pub(super) fn expr(&mut self, expr: &Expr, state: &State) {
        match expr {
            Expr::Ident { name, span, res } => self.read(name, *span, *res, state),
            Expr::Lambda {
                params,
                body,
                frame,
                ..
            } => {
                let bound = params.binding_names();
                self.inner.push(Inner {
                    set: bound.iter().cloned().collect(),
                    bound,
                    captures: frame.captures.clone(),
                    deferred: true,
                });
                self.expr(body, state);
                self.inner.pop();
            }
            Expr::Comprehension {
                kind,
                clauses,
                frame,
                ..
            } => {
                if let Some(CompClause::For(head)) = clauses.first() {
                    self.expr(&head.iter, state);
                }
                self.inner.push(Inner {
                    bound: comprehension_names(clauses),
                    set: HashSet::new(),
                    captures: frame.captures.clone(),
                    deferred: false,
                });
                for (at, clause) in clauses.iter().enumerate() {
                    match clause {
                        CompClause::For(head) => {
                            if at > 0 {
                                self.expr(&head.iter, state);
                            }
                            if let Some(inner) = self.inner.last_mut() {
                                inner.set.extend(head.names().cloned());
                            }
                        }
                        CompClause::If(cond) => self.expr(cond, state),
                    }
                }
                for item in kind.exprs() {
                    self.expr(item, state);
                }
                self.inner.pop();
            }
            _ => {
                for child in child_exprs(expr) {
                    self.expr(child, state);
                }
            }
        }
    }

    /// A read of `name` at `span`: set on every path here, and for a nested
    /// function, everything it captures from this scope.
    pub(super) fn read(&mut self, name: &str, span: Span, res: Res, state: &State) {
        let Some(res) = self.through_inner(name, span, res) else {
            return;
        };
        if !state.live || !self.owns(name, res) || self.checker.unknown_at(span).is_some() {
            return;
        }
        if !state.set.contains(name) {
            let diag = self.not_set(name, span);
            self.found.push(diag);
            return;
        }
        let missing: Vec<String> = self
            .scope()
            .nested
            .get(name)
            .into_iter()
            .flatten()
            .filter(|captured| !state.set.contains(*captured))
            .cloned()
            .collect();
        for captured in missing {
            let checker = self.checker;
            let mut diag = checker.diag(
                codes::NOT_SET,
                span,
                format!("{name} uses {captured}, which might not be set here"),
            );
            if let Some(first) = self.scope().first.get(&captured) {
                diag = diag.with_label(checker.lines, *first, format!("{captured} is set here"));
            }
            self.found
                .push(diag.with_hint(format!("use {name} only after {captured} is set")));
        }
    }

    /// What a read of `name`, resolved to `res` inside the lambdas and
    /// comprehensions around the walk, reads from the scope being checked: the
    /// name through what the outermost captures, or the name itself where only
    /// comprehensions are around. `None` when it reads nothing of the scope now:
    /// a name one of them binds (reported if a later clause sets it), or a
    /// global a lambda reads when it is called.
    fn through_inner(&mut self, name: &str, span: Span, res: Res) -> Option<Res> {
        if let Some(inner) = self
            .inner
            .iter()
            .rev()
            .find(|i| i.bound.iter().any(|b| b == name))
        {
            if !inner.set.contains(name) && self.checker.unknown_at(span).is_none() {
                let diag = self
                    .checker
                    .diag(
                        codes::NOT_SET,
                        span,
                        format!(
                            "{name} is not set yet here: the for clause that sets it comes later"
                        ),
                    )
                    .with_hint(format!(
                        "move the for clause that binds {name} before this use"
                    ));
                self.found.push(diag);
            }
            return None;
        }
        let Some(outermost) = self.inner.first() else {
            return Some(res);
        };
        if let Some((_, at)) = outermost
            .captures
            .iter()
            .find(|(captured, _)| captured == name)
        {
            return Some(*at);
        }
        if self.inner.iter().any(|inner| inner.deferred) {
            None
        } else {
            Some(res)
        }
    }

    /// `name` is read before every path set it.
    fn not_set(&self, name: &str, span: Span) -> Diagnostic {
        let checker = self.checker;
        let diag = checker.diag(
            codes::NOT_SET,
            span,
            format!("{name} might not be set here"),
        );
        let Some(first) = self.scope().first.get(name).copied() else {
            return diag.with_hint(format!("make sure every path sets {name} before this line"));
        };
        if first.start > span.start {
            if crate::builtins::is_builtin(name) {
                return diag
                    .with_label(
                        checker.lines,
                        first,
                        format!("this {name} shadows the builtin {name} in the whole scope"),
                    )
                    .with_hint(format!(
                        "rename this variable to keep using the builtin {name}"
                    ));
            }
            return diag
                .with_label(
                    checker.lines,
                    first,
                    format!("{name} is set here, below this use"),
                )
                .with_hint(format!("move this use below line {}", first.line));
        }
        diag.with_label(
            checker.lines,
            first,
            format!("{name} is set here, but not on every path to this use"),
        )
        .with_hint(format!(
            "declare {name} before the block with such {name} = …, then set it inside with {name} = …"
        ))
    }

    /// A function defined in a top-level loop or handler captures the names
    /// that pass binds, which must be set where it is defined.
    pub(super) fn defined_in_loop(
        &mut self,
        name: &str,
        span: Span,
        frame: &FrameLayout,
        state: &State,
    ) {
        if !state.live {
            return;
        }
        for (captured, at) in &frame.captures {
            let later = self
                .scope()
                .first
                .get(captured)
                .is_none_or(|first| first.start > span.start);
            if !matches!(at, Res::GlobalCell(_)) || later || state.set.contains(captured) {
                continue;
            }
            let checker = self.checker;
            let mut diag = checker.diag(
                codes::NOT_SET,
                span,
                format!("{name} keeps this pass's {captured}, which is not set yet where {name} is defined"),
            );
            if let Some(first) = self.scope().first.get(captured) {
                diag = diag.with_label(checker.lines, *first, format!("{captured} is set here"));
            }
            self.found
                .push(diag.with_hint(format!("define {name} below the line that sets {captured}")));
        }
    }

    /// Class `class`'s constants, set in order where the class is defined, like
    /// top-level `so` lines: each initializer reads only what is set there, a
    /// constant of the class itself included once its own line has run.
    pub(super) fn class_consts(&mut self, class: &str, consts: &[Stmt], state: &State) {
        let decls: Vec<(&str, &Expr, Span)> = consts
            .iter()
            .filter_map(|constant| match constant {
                Stmt::ConstDecl {
                    name, expr, span, ..
                } => Some((name.as_str(), expr, *span)),
                _ => None,
            })
            .collect();
        for (at, (own, expr, _)) in decls.iter().enumerate() {
            self.expr(expr, state);
            let mut reads = Vec::new();
            own_const_reads(expr, class, &mut reads);
            for (name, span) in reads {
                let Some((_, _, set_at)) = decls[at..].iter().find(|(n, _, _)| *n == name) else {
                    continue;
                };
                let checker = self.checker;
                let diag = checker
                    .diag(
                        codes::NOT_SET,
                        span,
                        format!("{class}.{name} is not set yet here"),
                    )
                    .with_label(
                        checker.lines,
                        *set_at,
                        format!("{class}.{name} is set here"),
                    )
                    .with_hint(format!("move so {name} above so {own}"));
                self.found.push(diag);
            }
        }
    }
}

/// Each `class.NAME` that `expr` reads right where it runs (a lambda's body runs
/// later), with its span.
fn own_const_reads<'e>(expr: &'e Expr, class: &str, out: &mut Vec<(&'e str, Span)>) {
    match expr {
        Expr::Lambda { .. } => {}
        Expr::Attr { obj, name, span } if matches!(&**obj, Expr::Ident { name: base, res: Res::Class, .. } if base == class) =>
        {
            out.push((name.as_str(), *span));
        }
        _ => {
            for child in child_exprs(expr) {
                own_const_reads(child, class, out);
            }
        }
    }
}
