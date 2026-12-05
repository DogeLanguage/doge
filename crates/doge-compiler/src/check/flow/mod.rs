//! Definite assignment and redeclaration, one scope at a time (a function body,
//! or a file's top level): a name is read only where every path to the read has
//! set it, `such` never declares a name the scope may already hold, a `so`
//! constant is bound once and never reassigned, and a loop variable or a caught
//! error's name never reuses another name of its scope. A scope checks only its
//! own names: a global read inside a function is checked when it runs.

use super::*;
use crate::ast::{hoisted_names, FrameLayout, Res};
use scope::Scope;

mod names;
mod scope;

/// Check every scope of `script`. `session` names what earlier REPL snippets
/// set, and `session_consts` their constants.
pub(super) fn file(
    checker: &Checker,
    script: &Script,
    (session, session_consts): (&[String], &[String]),
) -> Vec<Diagnostic> {
    let stmts = &script.stmts;
    let direct: HashSet<&str> = stmts
        .iter()
        .filter_map(|stmt| match stmt {
            Stmt::FuncDef { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let own = hoisted_names(stmts)
        .into_iter()
        .filter(|name| !direct.contains(name.as_str()))
        .collect();
    let mut scope = Scope::new(own, stmts, true);
    let rebound = crate::resolve::plain_names(stmts);
    scope.inherited = session_consts
        .iter()
        .filter(|name| !rebound.contains(*name))
        .cloned()
        .collect();
    let mut flow = Flow {
        checker,
        scopes: vec![scope],
        inner: Vec::new(),
        breaks: Vec::new(),
        found: Vec::new(),
    };
    let start = State {
        set: session.iter().cloned().collect(),
        declared: HashSet::new(),
        live: true,
    };
    flow.block(stmts, start);
    flow.found
}

/// What the paths through a scope have done by some point.
#[derive(Clone)]
struct State {
    /// The scope's names every path here has set.
    set: HashSet<String>,
    /// The scope's names some path here has declared.
    declared: HashSet<String>,
    /// Whether any path reaches here.
    live: bool,
}

impl State {
    /// Where two paths meet.
    fn join(self, other: State) -> State {
        if !self.live {
            return other;
        }
        if !other.live {
            return self;
        }
        State {
            set: self.set.intersection(&other.set).cloned().collect(),
            declared: self.declared.union(&other.declared).cloned().collect(),
            live: true,
        }
    }

    /// The state after an `anyway` block that ran from wherever the `pls` it
    /// cleans up for may have stopped, once that `pls` ended at `self`.
    fn then(self, cleaned: State) -> State {
        State {
            set: self.set.union(&cleaned.set).cloned().collect(),
            declared: self.declared.union(&cleaned.declared).cloned().collect(),
            live: self.live && cleaned.live,
        }
    }

    fn dead(mut self) -> State {
        self.live = false;
        self
    }
}

/// A lambda or comprehension the walk is inside: what it binds itself, which
/// of those are set so far, what it captures, and whether its code runs later
/// (a lambda's) rather than right where it is written.
struct Inner {
    bound: Vec<String>,
    set: HashSet<String>,
    captures: Vec<(String, Res)>,
    deferred: bool,
}

/// How a name is bound.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Binder {
    Such,
    So,
}

struct Flow<'c, 'a> {
    checker: &'c Checker<'a>,
    /// The scope being checked, innermost last, with the ones it is nested in.
    scopes: Vec<Scope>,
    /// The lambdas and comprehensions around the walk, innermost last, inside
    /// the scope being checked.
    inner: Vec<Inner>,
    /// For each loop around the walk, the state at each `bork` out of it.
    breaks: Vec<Vec<State>>,
    found: Vec<Diagnostic>,
}

impl Flow<'_, '_> {
    fn scope(&self) -> &Scope {
        self.scopes
            .last()
            .expect("compiler bug: a scope is always being checked")
    }

    fn scope_mut(&mut self) -> &mut Scope {
        self.scopes
            .last_mut()
            .expect("compiler bug: a scope is always being checked")
    }

    fn block(&mut self, stmts: &[Stmt], mut state: State) -> State {
        for stmt in stmts {
            state = self.stmt(stmt, state);
        }
        state
    }

    fn stmt(&mut self, stmt: &Stmt, mut state: State) -> State {
        match stmt {
            Stmt::Decl {
                names,
                rest,
                expr,
                name_spans,
                span,
                ..
            } => {
                self.expr(expr, &state);
                let single = names.len() == 1 && rest.is_none();
                for (name, at) in names.iter().chain(rest).zip(name_spans) {
                    let drop_such = single.then(|| span.to(*at));
                    self.bind(name, (*at, drop_such), Binder::Such, &mut state);
                }
                state
            }
            Stmt::ConstDecl {
                name, expr, span, ..
            } => {
                self.expr(expr, &state);
                self.bind(name, (*span, None), Binder::So, &mut state);
                state
            }
            Stmt::Assign {
                targets,
                rest,
                expr,
                op,
                span,
                ..
            } => {
                for target in targets.iter().chain(rest) {
                    match target {
                        Expr::Ident {
                            name,
                            span: at,
                            res,
                        } if op.is_some() => self.read(name, *at, *res, &state),
                        Expr::Ident { .. } => {}
                        other => self.expr(other, &state),
                    }
                }
                self.expr(expr, &state);
                for target in targets.iter().chain(rest) {
                    if let Expr::Ident { name, res, .. } = target {
                        self.assign(name, *span, *res, &mut state);
                    }
                }
                state
            }
            Stmt::Bark { expr, .. } | Stmt::ExprStmt { expr } => {
                self.expr(expr, &state);
                state
            }
            Stmt::Bonk { expr, .. } => {
                self.expr(expr, &state);
                state.dead()
            }
            Stmt::Return { expr, .. } => {
                if let Some(expr) = expr {
                    self.expr(expr, &state);
                }
                state.dead()
            }
            Stmt::Amaze { cond, message, .. } => {
                self.expr(cond, &state);
                if let Some(message) = message {
                    self.expr(message, &state);
                }
                state
            }
            Stmt::Bork { .. } => {
                if let Some(breaks) = self.breaks.last_mut() {
                    breaks.push(state.clone());
                }
                state.dead()
            }
            Stmt::Continue { .. } => state.dead(),
            Stmt::Import { .. } => state,
            Stmt::If {
                branches,
                else_body,
                ..
            } => self.if_chain(branches, else_body.as_deref(), state),
            Stmt::For {
                vars,
                rest,
                iter,
                body,
                var_spans,
                ..
            } => {
                self.expr(iter, &state);
                let vars: Vec<(&String, Span)> = vars
                    .iter()
                    .chain(rest)
                    .zip(var_spans.iter().copied())
                    .collect();
                self.looped(&vars, body, state, false)
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond, &state);
                let forever = matches!(cond, Expr::Bool { value: true, .. });
                self.looped(&[], body, state, forever)
            }
            Stmt::Try {
                body,
                catch,
                cleanup,
                ..
            } => {
                let entry = state.clone();
                let tried = self.block(body, state);
                let after = match catch {
                    Some(catch) => {
                        let names: Vec<(&String, Span)> =
                            catch.name.iter().map(|name| (name, catch.span)).collect();
                        let caught = self.scoped(&names, &catch.body, entry.clone());
                        tried.join(caught)
                    }
                    None => tried,
                };
                match cleanup {
                    Some(cleanup) => {
                        let cleaned = self.block(cleanup, entry.join(after.clone()));
                        after.then(cleaned)
                    }
                    None => after,
                }
            }
            Stmt::FuncDef {
                name,
                params,
                body,
                span,
                frame,
            } => {
                if self.scope().top {
                    self.defined_in_loop(name, *span, frame, &state);
                }
                if self.scope().own.contains(name) && state.live {
                    state.set.insert(name.clone());
                    state.declared.insert(name.clone());
                }
                let binding: Vec<(String, Span)> = params
                    .params
                    .iter()
                    .map(|param| (param.name.clone(), param.span))
                    .chain(params.vararg.iter().map(|rest| (rest.clone(), *span)))
                    .collect();
                let itself = (frame.itself != Res::Unresolved).then_some(name.as_str());
                self.function(&binding, itself, body, frame);
                state
            }
            Stmt::ObjDef {
                name,
                methods,
                consts,
                ..
            } => {
                self.class_consts(name, consts, &state);
                for method in methods {
                    if let Stmt::FuncDef {
                        params,
                        body,
                        span,
                        frame,
                        ..
                    } = method
                    {
                        let mut binding = vec![("self".to_string(), *span)];
                        binding.extend(
                            params
                                .params
                                .iter()
                                .map(|param| (param.name.clone(), param.span))
                                .chain(params.vararg.iter().map(|rest| (rest.clone(), *span))),
                        );
                        self.function(&binding, None, body, frame);
                    }
                }
                state
            }
        }
    }

    /// Check a function's body as a scope of its own.
    fn function(
        &mut self,
        binding: &[(String, Span)],
        itself: Option<&str>,
        body: &[Stmt],
        frame: &FrameLayout,
    ) {
        let scope = Scope::function(binding, itself, body, frame);
        let mut set: HashSet<String> = binding.iter().map(|(name, _)| name.clone()).collect();
        set.extend(itself.map(str::to_string));
        let start = State {
            declared: set.clone(),
            set,
            live: true,
        };
        let breaks = std::mem::take(&mut self.breaks);
        self.scopes.push(scope);
        self.block(body, start);
        self.scopes.pop();
        self.breaks = breaks;
    }

    fn if_chain(
        &mut self,
        branches: &[(Expr, Vec<Stmt>)],
        else_body: Option<&[Stmt]>,
        mut state: State,
    ) -> State {
        let mut out: Option<State> = None;
        let merge = |out: &mut Option<State>, end: State| {
            *out = Some(match out.take() {
                Some(seen) => seen.join(end),
                None => end,
            });
        };
        for (cond, body) in branches {
            self.expr(cond, &state);
            let taken = match cond {
                Expr::Bool { value: false, .. } => state.clone().dead(),
                _ => state.clone(),
            };
            let end = self.block(body, taken);
            merge(&mut out, end);
            if let Expr::Bool { value: true, .. } = cond {
                state = state.dead();
            }
        }
        let rest = match else_body {
            Some(body) => self.block(body, state),
            None => state,
        };
        merge(&mut out, rest);
        out.expect("compiler bug: an if has a branch")
    }

    /// A `for` or `while` loop: `vars` are its loop variables, and `forever` a
    /// `while true`, which only a `bork` leaves. Each pass starts from the state
    /// before the loop, since the body's names are fresh on every pass.
    fn looped(
        &mut self,
        vars: &[(&String, Span)],
        body: &[Stmt],
        state: State,
        forever: bool,
    ) -> State {
        self.breaks.push(Vec::new());
        let end = self.scoped(vars, body, state.clone());
        let breaks = self
            .breaks
            .pop()
            .expect("compiler bug: the loop pushed its breaks");
        let mut declared = state.declared.clone();
        declared.extend(end.declared.iter().cloned());
        for exit in &breaks {
            declared.extend(exit.declared.iter().cloned());
        }
        let mut after = if forever {
            breaks
                .into_iter()
                .reduce(State::join)
                .unwrap_or_else(|| state.clone().dead())
        } else {
            state
        };
        after.declared = declared;
        after
    }

    /// A loop body or handler whose loop variables or error name are `names`:
    /// set inside, gone after.
    fn scoped(&mut self, names: &[(&String, Span)], body: &[Stmt], mut state: State) -> State {
        for (name, span) in names {
            self.scoped_name(name, *span);
            state.set.insert((*name).clone());
        }
        let depth = self.scope().active.len();
        let entering: Vec<(String, Span)> = names
            .iter()
            .map(|(name, span)| ((*name).clone(), *span))
            .collect();
        self.scope_mut().active.extend(entering);
        let end = self.block(body, state);
        self.scope_mut().active.truncate(depth);
        end
    }
}
