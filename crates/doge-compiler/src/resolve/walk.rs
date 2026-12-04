//! The walk that writes each [`Res`] into a file's tree. Alongside the static
//! scoping it tracks the names declared so far, the declare-before-use rule: at
//! the top level a name is usable only below where it is bound, while a function
//! also sees every name the top level binds directly.

use std::collections::HashSet;

use super::frame::Frame;
use super::{Declaration, FileNames, Globals, Unknown};
use crate::ast::{
    child_funcdefs, stmt_bindings, Expr, FrameLayout, InterpPart, Params, Res, Script, Stmt,
};
use crate::builtins::{is_builtin, BUILTINS};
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

struct Walk<'a> {
    index: &'a ProgramIndex,
    file_id: u32,
    globals: Globals,
    /// The names a function sees from the top level.
    visible: HashSet<String>,
    /// The function frames around the walk, innermost last.
    frames: Vec<Frame>,
    flow: Flow,
    names: FileNames,
}

/// The declare-before-use state of the code being walked.
struct Flow {
    /// The names declared so far where the walk is.
    declared: HashSet<String>,
    in_function: bool,
    /// The functions around the walk, outermost first, by their spans.
    owners: Vec<Span>,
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

    fn expr(&mut self, expr: &mut Expr) {
        match expr {
            Expr::Ident { name, span, res } => *res = self.read(name, *span),
            Expr::List { items, .. } => self.exprs(items),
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

    /// An assignment target: a name is resolved as the variable it writes (a
    /// builtin of the same name is not one); an item's or field's object is read.
    fn target(&mut self, target: &mut Expr, augmented: bool) {
        let Expr::Ident { name, span, res } = target else {
            return self.expr(target);
        };
        if !self.in_scope(name, true) {
            self.unknown(*span);
        }
        *res = match self.frame_res(name) {
            Some(found) => found,
            None => self.global(name, true),
        };
        self.note(name, *res, augmented);
    }

    /// A name read as a value.
    fn read(&mut self, name: &str, span: Span) -> Res {
        if !self.in_scope(name, false) {
            self.unknown(span);
        }
        let res = match self.frame_res(name) {
            Some(found) => found,
            None => self.global(name, false),
        };
        self.note(name, res, true);
        res
    }

    fn frame_res(&self, name: &str) -> Option<Res> {
        self.frames.last()?.res(name)
    }

    /// A name no function frame binds, as the file's top level means it: a
    /// builtin, a top-level function, a global variable, an object, or a module.
    /// A write never means a builtin.
    fn global(&self, name: &str, write: bool) -> Res {
        let table = self.index.file(self.file_id);
        let slot = self.globals.slot(name);
        if !write {
            if let Some(at) = BUILTINS.iter().position(|b| b.name == name) {
                return Res::Builtin(at as u32);
            }
        }
        if let (true, Some(slot)) = (table.funcs.contains_key(name), slot) {
            return Res::Function(slot);
        }
        if let Some(slot) = slot {
            return Res::Global(slot);
        }
        if self.index.class_in(self.file_id, name).is_some() {
            return Res::Class;
        }
        if table.stdlib_imports.contains_key(name) || table.user_imports.contains_key(name) {
            return Res::Module;
        }
        Res::Unresolved
    }

    /// Where a binding statement here puts `name`: the innermost function's
    /// frame, else the file's globals.
    fn binding(&self, name: &str) -> Res {
        match self.frames.last() {
            Some(frame) => frame.res(name).unwrap_or_default(),
            None => match self.globals.slot(name) {
                Some(slot) if self.globals.slots[slot as usize].function => Res::Function(slot),
                Some(slot) => Res::Global(slot),
                None => Res::Unresolved,
            },
        }
    }

    /// Bind each of `names` where it lives, and declare it from here on.
    fn bind<'n>(&mut self, names: impl Iterator<Item = &'n String>) -> Vec<Res> {
        names
            .map(|name| {
                self.flow.declared.insert(name.clone());
                self.binding(name)
            })
            .collect()
    }

    /// Count a use of `name`, resolved to `res`, toward the frame that binds it
    /// (a nested function's use counts as a read) or the import it names.
    fn note(&mut self, name: &str, res: Res, read: bool) {
        match res {
            Res::Local(_) | Res::Cell(_) => {
                let mut captured = false;
                for frame in self.frames.iter().rev() {
                    if frame.owns(name) {
                        let usage = self.names.usage.frames.entry(frame.span.start);
                        let usage = usage.or_default();
                        usage.used.insert(name.to_string());
                        if read || captured {
                            usage.read.insert(name.to_string());
                        }
                        return;
                    }
                    captured = true;
                }
            }
            Res::Module => {
                self.names.usage.imports.insert(name.to_string());
            }
            _ => {}
        }
    }

    /// Whether the declare-before-use rule sees `name` here. Every builtin is
    /// readable; only a declared name is writable.
    fn in_scope(&self, name: &str, write: bool) -> bool {
        (!write && is_builtin(name))
            || self.flow.declared.contains(name)
            || (self.flow.in_function && self.visible.contains(name))
    }

    fn unknown(&mut self, span: Span) {
        let mut visible: Vec<String> = self.flow.declared.iter().cloned().collect();
        if self.flow.in_function {
            visible.extend(self.visible.iter().cloned());
        }
        visible.sort();
        visible.dedup();
        let unknown = Unknown {
            visible,
            sees_self: self.flow.declared.contains("self"),
            owners: self.flow.owners.clone(),
        };
        self.names.unknown.insert(span.start, unknown);
    }

    /// Record the variables `stmt` binds itself, where it starts.
    fn declare_variables(&mut self, stmt: &Stmt) {
        for (name, span) in stmt_bindings(stmt) {
            self.declare(name, span, true);
        }
    }

    fn declare(&mut self, name: &str, span: Span, variable: bool) {
        self.names.declarations.push(Declaration {
            name: name.to_string(),
            span,
            owner: self.flow.owners.last().copied(),
            variable,
        });
    }
}

/// A function or method definition being resolved.
struct Def<'d> {
    params: &'d Params,
    body: &'d mut [Stmt],
    span: Span,
    method: bool,
}
