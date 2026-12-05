//! Every name use, assignment target, and call site checked against the
//! program's symbols, as the resolver bound each name: what codegen and the
//! interpreter will reach.

use std::cell::RefCell;

use super::*;
use crate::ast::{child_funcdefs, Res};
use crate::stdlib::Module;
use crate::symbols::ProgramIndex;

pub(super) struct Resolver<'a> {
    pub(super) index: &'a ProgramIndex,
    pub(super) file_id: u32,
    pub(super) path: &'a str,
    pub(super) source: &'a str,
    pub(super) lines: &'a [String],
    /// Warnings found on the way; a statement's error never hides them.
    pub(super) warnings: RefCell<Vec<Diagnostic>>,
}

/// Where a use sits: the nested functions the innermost body defines, and the
/// class `self` is an instance of here.
#[derive(Default)]
pub(super) struct Scope<'s> {
    pub(super) nested: HashMap<&'s str, &'s Params>,
    /// In a method, and in a function, lambda, or comprehension written there
    /// that does not bind a `self` of its own: the method's class.
    pub(super) class: Option<u32>,
    /// Inside a method, the function, lambda, or comprehension that binds a
    /// `self` of its own, hiding the method's.
    pub(super) rebound_by: Option<&'static str>,
}

impl<'s> Scope<'s> {
    /// The scope of a function, lambda, or comprehension (`what`) written here,
    /// which binds `bound` itself.
    fn enter(&self, bound: &[String], what: &'static str) -> Scope<'s> {
        let rebinds = bound.iter().any(|b| b == "self");
        Scope {
            nested: self
                .nested
                .iter()
                .filter(|(name, _)| !bound.iter().any(|b| b == *name))
                .map(|(name, params)| (*name, *params))
                .collect(),
            class: if rebinds { None } else { self.class },
            rebound_by: match self.class {
                Some(_) if rebinds => Some(what),
                _ => self.rebound_by,
            },
        }
    }
}

/// What a module name refers to.
pub(super) enum Import {
    Stdlib(&'static Module),
    User(u32),
}

impl Resolver<'_> {
    /// Every error in the file, at most one per simple statement, then every
    /// warning.
    pub(super) fn file(&self, script: &Script) -> Vec<Diagnostic> {
        let top = Scope::default();
        let mut out = Vec::new();
        for stmt in &script.stmts {
            match stmt {
                Stmt::FuncDef { body, .. } => self.function(body, &top, &mut out),
                Stmt::ObjDef { name, methods, .. } => {
                    self.class_body(name, stmt, &mut out);
                    let class = self
                        .class(name)
                        .expect("compiler bug: every top-level object is indexed");
                    let method = Scope {
                        class: Some(class.id),
                        ..Scope::default()
                    };
                    for def in methods {
                        if let Stmt::FuncDef { body, .. } = def {
                            self.function(body, &method, &mut out);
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

    /// Check a function or method body whose own names (beyond those it
    /// defines) `around` describes, knowing the functions it nests directly.
    fn function<'s>(&self, body: &'s [Stmt], around: &Scope<'s>, out: &mut Vec<Diagnostic>) {
        let scope = Scope {
            nested: child_funcdefs(body)
                .into_iter()
                .map(|def| (def.name, def.params))
                .collect(),
            class: around.class,
            rebound_by: around.rebound_by,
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
            | Stmt::ExprStmt { expr } => keep(out, self.expr(expr, scope)),
            Stmt::Bonk { expr, .. } => keep(
                out,
                self.expr(expr, scope)
                    .and_then(|()| self.bonk_operand(expr)),
            ),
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
            Stmt::Try { .. } => {
                crate::ast::for_each_child_block(stmt, &mut |block| self.stmts(block, scope, out));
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
            Stmt::FuncDef { body, params, .. } => {
                let inner = scope.enter(&params.binding_names(), "this function");
                self.function(body, &inner, out)
            }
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
            Expr::Ident { name, res, .. } => self.writable(name, *res, ident_span, scope),
            Expr::Index { obj, index, .. } => {
                self.expr(obj, scope)?;
                self.expr(index, scope)
            }
            Expr::Attr { obj, span, .. } => {
                self.error_attribute_target(target, scope)?;
                self.const_target(target, scope)?;
                if self.import(obj).is_some() {
                    return Err(self
                        .diag(codes::MODULE_REASSIGN, *span, "cannot assign into a module")
                        .with_hint("a module's members are read-only"));
                }
                self.expr(obj, scope)
            }
            _ => Ok(()),
        }
    }

    /// A function, object, or module name is a fixed binding, not a variable.
    fn writable(&self, name: &str, res: Res, span: Span, scope: &Scope) -> Result<(), Diagnostic> {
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
        match res {
            Res::Function(_) => Err(fixed(codes::FUNCTION_REASSIGN, "a function")),
            Res::Class => Err(fixed(codes::OBJECT_REASSIGN, "an object definition")),
            Res::Module => Err(fixed(codes::MODULE_REASSIGN, "a module")),
            _ => Ok(()),
        }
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
            Expr::Ident { name, span, res } => self.value_name(name, *res, *span),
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
            Expr::SuperCall {
                method,
                args,
                kwargs,
                span,
                ..
            } => {
                let site = CallSite {
                    args,
                    kwargs,
                    span: *span,
                };
                self.super_call(method, site, scope)
            }
            Expr::StrInterp { parts, .. } => {
                for part in parts {
                    if let InterpPart::Expr(hole, _) = part {
                        self.expr(hole, scope)?;
                    }
                }
                Ok(())
            }
            Expr::Lambda { params, body, .. } => {
                let inner = scope.enter(&params.binding_names(), "a much function");
                self.expr(body, &inner)
            }
            Expr::Comprehension { kind, clauses, .. } => {
                let names = crate::ast::comprehension_names(clauses);
                let inner = scope.enter(&names, "a comprehension");
                for (at, part) in crate::ast::comprehension_exprs(kind, clauses).enumerate() {
                    self.expr(part, if at == 0 { scope } else { &inner })?;
                }
                Ok(())
            }
            Expr::Spread { expr, .. } => self.expr(expr, scope),
        }
    }

    /// A bare name read as a value: anything but a module, which is only a
    /// namespace for its members.
    fn value_name(&self, name: &str, res: Res, span: Span) -> Result<(), Diagnostic> {
        if res != Res::Module {
            return Ok(());
        }
        match self.first_member(name) {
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
        match self.import(obj) {
            Some((base, Import::Stdlib(module))) => {
                if module.const_fn(name).is_some() || module.func(name).is_some() {
                    return Ok(());
                }
                Err(self.unknown_member(base, name, module, span))
            }
            Some((base, Import::User(fid))) => {
                let table = self.index.file(fid);
                if self.index.class_in(fid, name).is_some()
                    || table.consts.contains(name)
                    || table.funcs.contains_key(name)
                {
                    return Ok(());
                }
                Err(self.unknown_user_member(base, fid, name, span))
            }
            None => match self.named_class(obj) {
                Some((class, label)) => {
                    self.expr(obj, scope)?;
                    self.class_const(class, &label, name, span)
                }
                None => self.expr(obj, scope),
            },
        }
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
