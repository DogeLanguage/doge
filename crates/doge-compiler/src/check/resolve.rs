//! The resolution pass: every name use, assignment target, and call site checked
//! against the program's symbols, scoped exactly as codegen resolves them (a
//! function's own and enclosing frames shadow the file's top-level names). It
//! runs after the scope checks, so every name it meets is declared.

use std::cell::RefCell;

use super::*;
use crate::ast::{child_funcdefs, hoisted_names};
use crate::stdlib::Module;
use crate::symbols::{Class, FileTable, ProgramIndex};

pub(super) struct Resolver<'a> {
    pub(super) index: &'a ProgramIndex,
    pub(super) file_id: u32,
    pub(super) path: &'a str,
    pub(super) source: &'a str,
    pub(super) lines: &'a [String],
    /// Warnings found on the way; a statement's error never hides them.
    pub(super) warnings: RefCell<Vec<Diagnostic>>,
}

/// Where a use sits: the names bound in each enclosing function frame (empty at
/// the top level, whose names live in the file table), the nested functions the
/// innermost body defines, and the class whose method body this directly is.
#[derive(Default)]
pub(super) struct Scope<'s> {
    frames: Vec<HashSet<String>>,
    pub(super) nested: HashMap<&'s str, &'s Params>,
    pub(super) class: Option<u32>,
}

impl Scope<'_> {
    /// Is `name` bound by a function frame here? A local shadows every top-level
    /// meaning of the name: function, object, or module.
    pub(super) fn is_local(&self, name: &str) -> bool {
        self.frames.iter().any(|frame| frame.contains(name))
    }
}

impl Resolver<'_> {
    /// Every error in the file, at most one per simple statement, then every
    /// warning.
    pub(super) fn file(&self, script: &Script) -> Vec<Diagnostic> {
        let top = Scope::default();
        let mut out = Vec::new();
        for stmt in &script.stmts {
            match stmt {
                Stmt::FuncDef { params, body, .. } => {
                    self.function(params, body, &top, None, &mut out)
                }
                Stmt::ObjDef { name, methods, .. } => {
                    let class = self
                        .class(name)
                        .expect("compiler bug: every top-level object is indexed")
                        .id;
                    for method in methods {
                        if let Stmt::FuncDef { params, body, .. } = method {
                            self.function(params, body, &top, Some(class), &mut out);
                        }
                    }
                }
                Stmt::Import { .. } => {}
                other => self.stmt(other, &top, &mut out),
            }
        }
        out.append(&mut self.warnings.take());
        out
    }

    /// Check a function body in its own frame: `self` for a method, its
    /// parameters, and every name its body binds, on top of `enclosing`'s frames.
    fn function<'s>(
        &self,
        params: &'s Params,
        body: &'s [Stmt],
        enclosing: &Scope<'s>,
        class: Option<u32>,
        out: &mut Vec<Diagnostic>,
    ) {
        let mut frame: HashSet<String> = params.binding_names().into_iter().collect();
        if class.is_some() {
            frame.insert("self".to_string());
        }
        frame.extend(hoisted_names(body));
        let mut frames = enclosing.frames.clone();
        frames.push(frame);
        let scope = Scope {
            frames,
            nested: child_funcdefs(body)
                .into_iter()
                .map(|def| (def.name, def.params))
                .collect(),
            class,
        };
        self.stmts(body, &scope, out);
    }

    fn stmts<'s>(&self, stmts: &'s [Stmt], scope: &Scope<'s>, out: &mut Vec<Diagnostic>) {
        for stmt in stmts {
            self.stmt(stmt, scope, out);
        }
    }

    /// Check one statement: its first error is kept, and the statements in its
    /// blocks are checked whatever its header held.
    fn stmt<'s>(&self, stmt: &'s Stmt, scope: &Scope<'s>, out: &mut Vec<Diagnostic>) {
        match stmt {
            Stmt::ConstDecl { expr, .. }
            | Stmt::Decl { expr, .. }
            | Stmt::Bark { expr, .. }
            | Stmt::Bonk { expr, .. }
            | Stmt::ExprStmt { expr } => keep(out, self.expr(expr, scope)),
            Stmt::Assign {
                targets,
                rest,
                expr,
                op,
                span,
                ..
            } => keep(
                out,
                self.expr(expr, scope).and_then(|()| {
                    targets.iter().chain(rest).try_for_each(|target| {
                        let ident_span = if op.is_some() { target.span() } else { *span };
                        self.target(target, ident_span, scope)
                    })
                }),
            ),
            Stmt::If {
                branches,
                else_body,
                ..
            } => {
                for (cond, body) in branches {
                    keep(out, self.expr(cond, scope));
                    self.stmts(body, scope, out);
                }
                if let Some(body) = else_body {
                    self.stmts(body, scope, out);
                }
            }
            Stmt::For { iter, body, .. } => {
                keep(out, self.expr(iter, scope));
                self.stmts(body, scope, out);
            }
            Stmt::While { cond, body, .. } => {
                keep(out, self.expr(cond, scope));
                self.stmts(body, scope, out);
            }
            Stmt::Try { body, handler, .. } => {
                self.stmts(body, scope, out);
                self.stmts(handler, scope, out);
            }
            Stmt::Return { expr, .. } => {
                if let Some(expr) = expr {
                    keep(out, self.expr(expr, scope));
                }
            }
            Stmt::Amaze { cond, message, .. } => keep(
                out,
                self.expr(cond, scope).and_then(|()| {
                    message
                        .as_ref()
                        .map_or(Ok(()), |message| self.expr(message, scope))
                }),
            ),
            Stmt::Bork { .. } | Stmt::Continue { .. } => {}
            Stmt::FuncDef { params, body, .. } => self.function(params, body, scope, None, out),
            Stmt::Import { module, span, .. } => keep(
                out,
                Err(self
                    .diag(
                        codes::NESTED_IMPORT,
                        *span,
                        "so imports live at the top of the script",
                    )
                    .with_hint(format!("move so {module} to the top level"))),
            ),
            Stmt::ObjDef { name, span, .. } => keep(
                out,
                Err(self
                    .diag(
                        codes::NESTED_OBJECT,
                        *span,
                        "define this object at the top level",
                    )
                    .with_hint(format!("move many {name} out to the top level"))),
            ),
        }
    }

    /// An assignment target: a name must be a variable (`ident_span` anchors that
    /// error), and a field target must not be a module member.
    fn target<'s>(
        &self,
        target: &'s Expr,
        ident_span: Span,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        match target {
            Expr::Ident { name, .. } => self.writable(name, ident_span, scope),
            Expr::Index { obj, index, .. } => {
                self.expr(obj, scope)?;
                self.expr(index, scope)
            }
            Expr::Attr { obj, span, .. } => {
                if let Expr::Ident { name: base, .. } = obj.as_ref() {
                    if self.module(base, scope).is_some() || self.user_module(base, scope).is_some()
                    {
                        return Err(self
                            .diag(codes::MODULE_REASSIGN, *span, "cannot assign into a module")
                            .with_hint("a module's members are read-only"));
                    }
                }
                self.expr(obj, scope)
            }
            _ => Ok(()),
        }
    }

    /// A function, object, or module name is a fixed binding, not a variable.
    fn writable(&self, name: &str, span: Span, scope: &Scope) -> Result<(), Diagnostic> {
        let fixed = |code: Code, what: &str| {
            self.diag(
                code,
                span,
                format!("{name} is {what}, so it cannot be reassigned"),
            )
            .with_hint("pick a different variable name")
        };
        if scope.nested.contains_key(name) {
            return Err(fixed(codes::FUNCTION_REASSIGN, "a function"));
        }
        if scope.is_local(name) {
            return Ok(());
        }
        if self.table().funcs.contains_key(name) {
            return Err(fixed(codes::FUNCTION_REASSIGN, "a function"));
        }
        if self.class(name).is_some() {
            return Err(fixed(codes::OBJECT_REASSIGN, "an object definition"));
        }
        if self.module(name, scope).is_some() || self.user_module(name, scope).is_some() {
            return Err(fixed(codes::MODULE_REASSIGN, "a module"));
        }
        Ok(())
    }

    pub(super) fn exprs<'s>(&self, exprs: &'s [Expr], scope: &Scope<'s>) -> Result<(), Diagnostic> {
        for expr in exprs {
            self.expr(expr, scope)?;
        }
        Ok(())
    }

    pub(super) fn expr<'s>(&self, expr: &'s Expr, scope: &Scope<'s>) -> Result<(), Diagnostic> {
        match expr {
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Str { .. }
            | Expr::Bool { .. }
            | Expr::None { .. } => Ok(()),
            Expr::Ident { name, span } => self.value_name(name, *span, scope),
            Expr::List { items, .. } | Expr::Set { items, .. } => self.exprs(items, scope),
            Expr::Dict { entries, .. } => {
                for (key, value) in entries {
                    self.expr(key, scope)?;
                    self.expr(value, scope)?;
                }
                Ok(())
            }
            Expr::Binary { lhs, rhs, .. } => {
                self.expr(lhs, scope)?;
                self.expr(rhs, scope)
            }
            Expr::Unary { operand, .. } => self.expr(operand, scope),
            Expr::Index { obj, index, .. } => {
                self.expr(obj, scope)?;
                self.expr(index, scope)
            }
            Expr::Slice {
                obj,
                start,
                end,
                step,
                ..
            } => {
                self.expr(obj, scope)?;
                for part in [start, end, step].into_iter().flatten() {
                    self.expr(part, scope)?;
                }
                Ok(())
            }
            Expr::Ternary {
                cond,
                then,
                otherwise,
                ..
            } => {
                self.expr(cond, scope)?;
                self.expr(then, scope)?;
                self.expr(otherwise, scope)
            }
            Expr::Call {
                callee,
                args,
                kwargs,
                span,
            } => {
                let site = CallSite {
                    args,
                    kwargs,
                    span: *span,
                };
                self.call(callee, site, scope)
            }
            Expr::Attr { obj, name, span } => self.attr(obj, name, *span, scope),
            Expr::SuperCall { method, args, span } => self.super_call(method, args, *span, scope),
            Expr::StrInterp { parts, .. } => {
                for part in parts {
                    if let InterpPart::Expr(hole) = part {
                        self.expr(hole, scope)?;
                    }
                }
                Ok(())
            }
        }
    }

    /// A bare name read as a value: anything but a module, which is only a
    /// namespace for its members.
    fn value_name(&self, name: &str, span: Span, scope: &Scope) -> Result<(), Diagnostic> {
        if scope.is_local(name)
            || crate::builtins::is_builtin(name)
            || self.table().funcs.contains_key(name)
            || self.class(name).is_some()
        {
            return Ok(());
        }
        match self.first_member(name, scope) {
            Some(member) => Err(self
                .diag(
                    codes::MODULE_MISUSE,
                    span,
                    format!("{name} is a module, not a value"),
                )
                .with_hint(format!("use a member: {name}.{member}(…)"))),
            None => Ok(()),
        }
    }

    /// `obj.name` read as a value: a module member must exist; any other object's
    /// fields are dynamic.
    fn attr<'s>(
        &self,
        obj: &'s Expr,
        name: &str,
        span: Span,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        if let Expr::Ident { name: base, .. } = obj {
            if let Some(module) = self.module(base, scope) {
                if module.const_fn(name).is_some() || module.func(name).is_some() {
                    return Ok(());
                }
                return Err(self.unknown_member(base, name, module, span));
            }
            if let Some(fid) = self.user_module(base, scope) {
                let table = self.index.file(fid);
                if self.index.class_in(fid, name).is_some()
                    || table.consts.contains(name)
                    || table.funcs.contains_key(name)
                {
                    return Ok(());
                }
                return Err(self.unknown_user_member(base, fid, name, span));
            }
        }
        self.expr(obj, scope)
    }

    pub(super) fn table(&self) -> &FileTable {
        self.index.file(self.file_id)
    }

    pub(super) fn class(&self, name: &str) -> Option<&Class> {
        self.index.class_in(self.file_id, name)
    }

    /// The stdlib module imported as `name` in this file, unless a local shadows it.
    pub(super) fn module(&self, name: &str, scope: &Scope) -> Option<&'static Module> {
        if scope.is_local(name) {
            return None;
        }
        self.table().stdlib_imports.get(name).copied()
    }

    /// The user module imported as `name` in this file (its file id), unless a
    /// local shadows it.
    pub(super) fn user_module(&self, name: &str, scope: &Scope) -> Option<u32> {
        if scope.is_local(name) {
            return None;
        }
        self.table().user_imports.get(name).copied()
    }

    /// The first member of the module imported as `name`, or `None` when `name`
    /// is not a module here. Drives the "module, not a value/function" hints.
    pub(super) fn first_member(&self, name: &str, scope: &Scope) -> Option<String> {
        if let Some(module) = self.module(name, scope) {
            return Some(module.first_member().to_string());
        }
        let fid = self.user_module(name, scope)?;
        Some(
            self.index
                .file(fid)
                .members
                .first()
                .cloned()
                .unwrap_or_default(),
        )
    }

    /// The "module has no member" diagnostic, listing the members it does have.
    pub(super) fn unknown_member(
        &self,
        module_name: &str,
        member: &str,
        module: &Module,
        span: Span,
    ) -> Diagnostic {
        let diag = self.diag(
            codes::MODULE_UNKNOWN_MEMBER,
            span,
            format!("{module_name} has no member {member}"),
        );
        self.suggest_member(
            diag,
            module_name,
            member,
            module.member_names(),
            &module.members(),
        )
    }

    /// The fix for `module.member` naming no member: the close one, else the
    /// whole list.
    fn suggest_member<'m>(
        &self,
        diag: Diagnostic,
        module_name: &str,
        member: &str,
        names: impl IntoIterator<Item = &'m str>,
        listed: &str,
    ) -> Diagnostic {
        match crate::diagnostics::best_match(member, names) {
            Some(close) => diag.with_hint(format!("did you mean {module_name}.{close}?")),
            None => diag.with_hint(format!("{module_name} has: {listed}")),
        }
    }

    /// The "module has no member" diagnostic for a user module.
    pub(super) fn unknown_user_member(
        &self,
        module_name: &str,
        fid: u32,
        member: &str,
        span: Span,
    ) -> Diagnostic {
        let names = &self.index.file(fid).members;
        let diag = self.diag(
            codes::MODULE_UNKNOWN_MEMBER,
            span,
            format!("{module_name} has no member {member}"),
        );
        let listed = names.join(", ");
        self.suggest_member(
            diag,
            module_name,
            member,
            names.iter().map(String::as_str),
            &listed,
        )
    }

    pub(super) fn diag(&self, code: Code, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::at(code, self.path, self.lines, span, message)
    }
}

/// Keep a statement's error, if it has one.
fn keep(out: &mut Vec<Diagnostic>, result: Result<(), Diagnostic>) {
    if let Err(diag) = result {
        out.push(diag);
    }
}
