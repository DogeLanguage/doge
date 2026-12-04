//! The walk that writes each [`Res`] into a file's tree. Alongside the static
//! scoping it tracks the names declared so far, the declare-before-use rule: at
//! the top level a name is usable only below where it is bound, while a function
//! also sees every name the top level binds directly.

use std::collections::HashSet;

use super::frame::Frame;
use super::{Declaration, FileNames, Globals};
use crate::ast::{child_funcdefs, Expr, FrameLayout, InterpPart, Params, Res, Script, Stmt};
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
    for stmt in &script.stmts {
        visible.extend(direct_names(stmt).map(str::to_string));
    }
    let mut walk = Walk {
        index,
        file_id,
        globals,
        visible,
        frames: Vec::new(),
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

/// The names a top-level statement binds itself, which every function sees.
fn direct_names(stmt: &Stmt) -> Box<dyn Iterator<Item = &str> + '_> {
    match stmt {
        Stmt::FuncDef { name, .. } | Stmt::ObjDef { name, .. } | Stmt::ConstDecl { name, .. } => {
            Box::new(std::iter::once(name.as_str()))
        }
        Stmt::Import { module, .. } => Box::new(std::iter::once(module.as_str())),
        Stmt::Decl { names, rest, .. } => Box::new(names.iter().chain(rest).map(String::as_str)),
        _ => Box::new(std::iter::empty()),
    }
}

pub(super) struct Walk<'a> {
    pub(super) index: &'a ProgramIndex,
    pub(super) file_id: u32,
    pub(super) globals: Globals,
    /// The names a function sees from the top level.
    pub(super) visible: HashSet<String>,
    /// The function frames around the walk, innermost last.
    pub(super) frames: Vec<Frame>,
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
                    self.stmts(body);
                }
                if let Some(body) = else_body {
                    self.stmts(body);
                }
            }
            Stmt::For {
                vars,
                rest,
                iter,
                body,
                slots,
                ..
            } => {
                self.expr(iter);
                *slots = self.bind(vars.iter().chain(rest.iter()));
                self.stmts(body);
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond);
                self.stmts(body);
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
                let def = Def {
                    params,
                    body,
                    span: *span,
                    method: false,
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
                self.stmts(body);
                *err_slot = self.bind(std::iter::once(&*err_name))[0];
                self.stmts(handler);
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
        let enclosing = if def.method { None } else { self.frames.last() };
        let frame = Frame::new(def.span, &binding, def.body, enclosing);

        let mut declared = if self.flow.in_function && !def.method {
            self.flow.declared.clone()
        } else {
            HashSet::new()
        };
        declared.extend(binding.iter().cloned());
        declared.extend(child_funcdefs(def.body).iter().map(|f| f.name.to_string()));
        let mut owners = if def.method {
            Vec::new()
        } else {
            self.flow.owners.clone()
        };
        owners.push(def.span);
        for param in &def.params.params {
            self.names.declarations.push(Declaration {
                name: param.name.clone(),
                span: param.span,
                owner: Some(def.span),
                variable: true,
            });
        }

        self.frames.push(frame);
        let outer = std::mem::replace(
            &mut self.flow,
            Flow {
                declared,
                in_function: true,
                owners,
            },
        );
        self.names.usage.frames.entry(def.span.start).or_default();
        self.stmts(def.body);
        self.flow = outer;
        let frame = self
            .frames
            .pop()
            .expect("compiler bug: the frame pushed above is still there");
        FrameLayout {
            binds,
            ..frame.layout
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
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Str { .. }
            | Expr::Bool { .. }
            | Expr::None { .. } => {}
        }
    }
}

/// A function or method definition being resolved.
struct Def<'d> {
    params: &'d Params,
    body: &'d mut [Stmt],
    span: Span,
    method: bool,
}
