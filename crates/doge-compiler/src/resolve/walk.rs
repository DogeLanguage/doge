//! The walk that writes each [`Res`] into a file's tree. Alongside the static
//! scoping it tracks the names declared so far, the declare-before-use rule: at
//! the top level a name is usable only below where it is bound, while a function
//! also sees every global of its file. A loop variable or a caught error's name
//! is declared only inside its loop or handler.

use std::collections::HashSet;

use super::frame::{self, Body, Frame};
use super::{Block, Declaration, FileNames, Globals};
use crate::ast::{
    child_funcdefs, hoisted_names, CompClause, CompKind, Expr, FrameLayout, InterpPart, Params,
    Res, Script, Stmt,
};
use crate::symbols::ProgramIndex;
use crate::token::Span;

/// Resolve `script`, file `file_id` of `index`, whose globals start as
/// `globals`; `session` names what earlier REPL snippets declared.
pub(super) fn file(
    script: &mut Script,
    index: &ProgramIndex,
    file_id: u32,
    mut globals: Globals,
    session: &[String],
) -> FileNames {
    globals.declare(&script.stmts);
    let mut visible: HashSet<String> = session.iter().cloned().collect();
    visible.extend(super::plain_names(&script.stmts));
    let mut walk = Walk {
        index,
        file_id,
        globals,
        visible,
        frames: Vec::new(),
        regions: Vec::new(),
        blocks: 0,
        flow: Flow {
            declared: session.iter().cloned().collect(),
            in_function: false,
            owners: Vec::new(),
        },
        names: FileNames::default(),
    };
    walk.stmts(&mut script.stmts);
    walk.names.globals = walk.globals.slots;
    walk.names
}

pub(super) struct Walk<'a> {
    pub(super) index: &'a ProgramIndex,
    pub(super) file_id: u32,
    pub(super) globals: Globals,
    /// The names a function sees from the top level.
    pub(super) visible: HashSet<String>,
    /// The function frames around the walk, innermost last.
    pub(super) frames: Vec<Frame>,
    /// The per-pass names of each top-level loop or handler around the walk,
    /// which a function defined there captures.
    regions: Vec<Vec<String>>,
    /// How many top-level blocks the walk is in: a function defined in one is a
    /// closure over its globals' cells, not a static definition.
    blocks: usize,
    pub(super) flow: Flow,
    pub(super) names: FileNames,
}

/// The declare-before-use state of the code being walked.
pub(super) struct Flow {
    /// The names declared so far where the walk is.
    pub(super) declared: HashSet<String>,
    pub(super) in_function: bool,
    /// The functions around the walk, outermost first, by their spans.
    pub(super) owners: Vec<Span>,
}

impl Walk<'_> {
    fn stmts(&mut self, stmts: &mut [Stmt]) {
        for stmt in stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &mut Stmt) {
        self.declare_variables(stmt);
        match stmt {
            Stmt::Decl {
                names,
                rest,
                expr,
                slots,
                ..
            } => {
                self.expr(expr);
                *slots = self.bind(names.iter().chain(rest.iter()));
            }
            Stmt::ConstDecl {
                name, expr, slot, ..
            } => {
                self.expr(expr);
                *slot = self.bind(std::iter::once(&*name))[0];
            }
            Stmt::Import { module, span, .. } => {
                self.declare(module, *span, false);
                self.flow.declared.insert(module.clone());
            }
            Stmt::Assign {
                targets,
                rest,
                expr,
                op,
                ..
            } => {
                self.expr(expr);
                for target in targets.iter_mut().chain(rest.iter_mut()) {
                    self.target(target, op.is_some());
                }
            }
            Stmt::Bark { expr, .. } | Stmt::Bonk { expr, .. } | Stmt::ExprStmt { expr } => {
                self.expr(expr)
            }
            Stmt::If {
                branches,
                else_body,
                ..
            } => {
                for (cond, body) in branches {
                    self.expr(cond);
                    self.block(body);
                }
                if let Some(body) = else_body {
                    self.block(body);
                }
            }
            Stmt::For {
                vars,
                rest,
                iter,
                body,
                slots,
                fresh,
                ..
            } => {
                self.expr(iter);
                let vars: Vec<String> = vars.iter().chain(rest.iter()).cloned().collect();
                let undeclared = self.undeclared(&vars);
                *slots = self.bind(vars.iter());
                let mut region = vars;
                region.extend(hoisted_names(body));
                *fresh = self.fresh(body);
                self.scoped(&undeclared, region, body);
            }
            Stmt::While {
                cond, body, fresh, ..
            } => {
                self.expr(cond);
                *fresh = self.fresh(body);
                self.scoped(&[], hoisted_names(body), body);
            }
            Stmt::FuncDef {
                name,
                params,
                body,
                span,
                frame,
            } => {
                self.declare(name, *span, false);
                self.flow.declared.insert(name.clone());
                let binds = self.binding(name);
                let closure = !self.frames.is_empty() || self.blocks > 0;
                let def = Def {
                    params,
                    body,
                    span: *span,
                    method: false,
                    itself: closure.then_some(name.as_str()),
                };
                **frame = self.function(def, binds);
            }
            Stmt::ObjDef {
                name,
                methods,
                span,
                ..
            } => {
                self.declare(name, *span, false);
                self.flow.declared.insert(name.clone());
                for method in methods {
                    if let Stmt::FuncDef {
                        params,
                        body,
                        span,
                        frame,
                        ..
                    } = method
                    {
                        let def = Def {
                            params,
                            body,
                            span: *span,
                            method: true,
                            itself: None,
                        };
                        **frame = self.function(def, Res::Unresolved);
                    }
                }
            }
            Stmt::Try {
                body,
                err_name,
                handler,
                err_slot,
                ..
            } => {
                self.block(body);
                let err = [err_name.clone()];
                let undeclared = self.undeclared(&err);
                *err_slot = self.bind(err.iter())[0];
                self.scoped(&undeclared, err.to_vec(), handler);
            }
            Stmt::Return { expr, .. } => {
                if let Some(expr) = expr {
                    self.expr(expr);
                }
            }
            Stmt::Amaze { cond, message, .. } => {
                self.expr(cond);
                if let Some(message) = message {
                    self.expr(message);
                }
            }
            Stmt::Bork { .. } | Stmt::Continue { .. } => {}
        }
    }

    /// Resolve a function or method body in a frame of its own, and lay the frame
    /// out. A method's frame binds `self` first and, like a top-level function's,
    /// captures nothing.
    fn function(&mut self, def: Def, binds: Res) -> FrameLayout {
        let mut binding = Vec::new();
        if def.method {
            binding.push("self".to_string());
        }
        binding.extend(def.params.binding_names());
        let frame = {
            let capture = |name: &str| self.capture(name, def.method);
            Frame::new(
                def.span,
                &binding,
                Body::Stmts(def.body),
                &capture,
                def.itself,
            )
        };

        let mut declared = if def.method {
            HashSet::new()
        } else {
            self.flow.declared.clone()
        };
        declared.extend(binding.iter().cloned());
        declared.extend(child_funcdefs(def.body).iter().map(|f| f.name.to_string()));
        let mut owners = if def.method {
            Vec::new()
        } else {
            self.flow.owners.clone()
        };
        owners.push(def.span);
        self.declare_params(def.params, def.span);
        let flow = Flow {
            declared,
            in_function: true,
            owners,
        };
        let body = def.body;
        let layout = self.inside(frame, flow, |walk| walk.stmts(body));
        FrameLayout { binds, ..layout }
    }

    /// Resolve a lambda in a frame of its own, which sees what is declared
    /// where it is written, like a nested function's.
    fn lambda(&mut self, params: &Params, body: &mut Expr, span: Span) -> FrameLayout {
        let binding = params.binding_names();
        let frame = {
            let capture = |name: &str| self.capture(name, false);
            Frame::new(span, &binding, Body::Expr(body), &capture, None)
        };
        let mut declared = self.flow.declared.clone();
        declared.extend(binding.iter().cloned());
        let mut owners = self.flow.owners.clone();
        owners.push(span);
        self.declare_params(params, span);
        let flow = Flow {
            declared,
            in_function: true,
            owners,
        };
        self.inside(frame, flow, |walk| walk.expr(body))
    }

    /// Resolve a comprehension: its first iterable here, the rest in a frame of
    /// its own whose clauses declare their variables in order, gone after it.
    fn comprehension(
        &mut self,
        kind: &mut CompKind,
        clauses: &mut [CompClause],
        span: Span,
    ) -> FrameLayout {
        if let Some(CompClause::For(head)) = clauses.first_mut() {
            self.expr(&mut head.iter);
        }
        let frame = {
            let capture = |name: &str| self.capture(name, false);
            Frame::new(
                span,
                &[],
                Body::Comprehension(kind, clauses),
                &capture,
                None,
            )
        };
        let flow = Flow {
            declared: self.flow.declared.clone(),
            in_function: self.flow.in_function,
            owners: self.flow.owners.clone(),
        };
        self.inside(frame, flow, |walk| {
            for (at, clause) in clauses.iter_mut().enumerate() {
                match clause {
                    CompClause::For(head) => {
                        if at > 0 {
                            walk.expr(&mut head.iter);
                        }
                        for (name, span) in head.names().zip(&head.var_spans) {
                            walk.record(name, *span, true, Some(Block::Comprehension));
                        }
                        head.slots = walk.bind(head.vars.iter().chain(head.rest.iter()));
                    }
                    CompClause::If(cond) => walk.expr(cond),
                }
            }
            match kind {
                CompKind::List(item) | CompKind::Set(item) => walk.expr(item),
                CompKind::Dict { key, value } => {
                    walk.expr(key);
                    walk.expr(value);
                }
            }
        })
    }

    /// Record each parameter of the function or lambda at `owner`.
    fn declare_params(&mut self, params: &Params, owner: Span) {
        for param in &params.params {
            self.names.declarations.push(Declaration {
                name: param.name.clone(),
                span: param.span,
                owner: Some(owner),
                variable: true,
                scoped: None,
            });
        }
    }

    /// Run `walk` inside `frame` with the declare-before-use state `flow`, and
    /// lay the frame out.
    fn inside(&mut self, frame: Frame, flow: Flow, walk: impl FnOnce(&mut Self)) -> FrameLayout {
        self.names.usage.frames.entry(frame.span.start).or_default();
        self.frames.push(frame);
        let blocks = std::mem::take(&mut self.blocks);
        let regions = std::mem::take(&mut self.regions);
        let outer = std::mem::replace(&mut self.flow, flow);
        walk(self);
        self.flow = outer;
        self.blocks = blocks;
        self.regions = regions;
        self.frames
            .pop()
            .expect("compiler bug: the frame pushed above is still there")
            .layout
    }

    /// A block of a compound statement.
    fn block(&mut self, body: &mut [Stmt]) {
        self.blocks += 1;
        self.stmts(body);
        self.blocks -= 1;
    }

    /// Which of `names` (loop variables or an error's name about to be bound)
    /// are not declared yet, so are gone again after their loop or handler.
    fn undeclared(&self, names: &[String]) -> Vec<String> {
        names
            .iter()
            .filter(|name| !self.flow.declared.contains(*name))
            .cloned()
            .collect()
    }

    /// A loop body or handler whose per-pass names at the top level are
    /// `region`. The loop variables or error name `scoped` are gone after it.
    fn scoped(&mut self, scoped: &[String], region: Vec<String>, body: &mut [Stmt]) {
        let top = self.frames.is_empty();
        if top {
            self.regions.push(region);
        }
        self.block(body);
        if top {
            self.regions.pop();
        }
        for name in scoped {
            self.flow.declared.remove(name);
        }
    }

    /// The cells of the innermost frame that a loop's `body` declares, which
    /// each pass renews so a closure keeps its own pass's binding.
    fn fresh(&self, body: &[Stmt]) -> Vec<(String, Res)> {
        let Some(frame) = self.frames.last() else {
            return Vec::new();
        };
        frame::declared_in(body)
            .into_iter()
            .filter_map(|name| match frame.res(&name) {
                Some(res @ Res::Cell(_)) => Some((name, res)),
                _ => None,
            })
            .collect()
    }

    /// Where the code around a function being defined holds `name` for it to
    /// capture: a cell of the enclosing frame, or the global cell of a
    /// top-level loop or handler the function is defined in.
    fn capture(&self, name: &str, method: bool) -> Option<Res> {
        if method {
            return None;
        }
        match self.frames.last() {
            Some(outer) => outer.capturable(name),
            None if self
                .regions
                .iter()
                .any(|region| region.iter().any(|n| n == name)) =>
            {
                match self.globals.res(name) {
                    Some(res @ Res::GlobalCell(_)) => Some(res),
                    _ => None,
                }
            }
            None => None,
        }
    }

    fn exprs(&mut self, exprs: &mut [Expr]) {
        for expr in exprs {
            self.expr(expr);
        }
    }

    pub(super) fn expr(&mut self, expr: &mut Expr) {
        match expr {
            Expr::Ident { name, span, res } => *res = self.read(name, *span),
            Expr::List { items, .. } | Expr::Set { items, .. } => self.exprs(items),
            Expr::Dict { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key);
                    self.expr(value);
                }
            }
            Expr::Binary { lhs, rhs, .. }
            | Expr::Index {
                obj: lhs,
                index: rhs,
                ..
            } => {
                self.expr(lhs);
                self.expr(rhs);
            }
            Expr::Unary { operand, .. } | Expr::Attr { obj: operand, .. } => self.expr(operand),
            Expr::Call {
                callee,
                args,
                kwargs,
                ..
            } => {
                self.expr(callee);
                self.exprs(args);
                for (_, value) in kwargs {
                    self.expr(value);
                }
            }
            Expr::Slice {
                obj,
                start,
                end,
                step,
                ..
            } => {
                self.expr(obj);
                for part in [start, end, step].into_iter().flatten() {
                    self.expr(part);
                }
            }
            Expr::Ternary {
                cond,
                then,
                otherwise,
                ..
            } => {
                self.expr(cond);
                self.expr(then);
                self.expr(otherwise);
            }
            Expr::SuperCall { args, .. } => self.exprs(args),
            Expr::StrInterp { parts, .. } => {
                for part in parts {
                    if let InterpPart::Expr(hole) = part {
                        self.expr(hole);
                    }
                }
            }
            Expr::Lambda {
                params,
                body,
                span,
                frame,
            } => **frame = self.lambda(params, body, *span),
            Expr::Comprehension {
                kind,
                clauses,
                span,
                frame,
            } => **frame = self.comprehension(kind, clauses, *span),
            Expr::Spread { expr, .. } => self.expr(expr),
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Str { .. }
            | Expr::Bool { .. }
            | Expr::None { .. } => {}
        }
    }
}

/// A function or method definition being resolved; `itself` is a closure's
/// own name.
struct Def<'d> {
    params: &'d Params,
    body: &'d mut [Stmt],
    span: Span,
    method: bool,
    itself: Option<&'d str>,
}
