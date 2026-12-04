//! The resolving half of the binder: every use in a body, against the frames
//! around it.

use super::bind::{At, Binder};
use super::Target;
use crate::ast::{Expr, FuncDefRef, InterpPart, Res, Stmt};
use crate::token::Span;

impl Binder<'_> {
    pub(super) fn walk_stmts(&mut self, at: At, stmts: &[Stmt]) {
        for stmt in stmts {
            self.walk_stmt(at, stmt);
        }
    }

    fn walk_stmt(&mut self, at: At, stmt: &Stmt) {
        match stmt {
            Stmt::Decl { expr, .. }
            | Stmt::ConstDecl { expr, .. }
            | Stmt::Bark { expr, .. }
            | Stmt::Bonk { expr, .. }
            | Stmt::ExprStmt { expr } => self.walk_expr(at, expr),
            Stmt::Return { expr, .. } => {
                if let Some(expr) = expr {
                    self.walk_expr(at, expr);
                }
            }
            Stmt::Amaze { cond, message, .. } => {
                self.walk_expr(at, cond);
                if let Some(message) = message {
                    self.walk_expr(at, message);
                }
            }
            Stmt::Assign {
                targets,
                rest,
                expr,
                ..
            } => {
                for target in targets.iter().chain(rest) {
                    self.walk_expr(at, target);
                }
                self.walk_expr(at, expr);
            }
            Stmt::If {
                branches,
                else_body,
                ..
            } => {
                for (cond, body) in branches {
                    self.walk_expr(at, cond);
                    self.walk_stmts(at, body);
                }
                if let Some(body) = else_body {
                    self.walk_stmts(at, body);
                }
            }
            Stmt::For { iter, body, .. } => {
                self.walk_expr(at, iter);
                self.walk_stmts(at, body);
            }
            Stmt::While { cond, body, .. } => {
                self.walk_expr(at, cond);
                self.walk_stmts(at, body);
            }
            Stmt::Try { body, handler, .. } => {
                self.walk_stmts(at, body);
                self.walk_stmts(at, handler);
            }
            Stmt::FuncDef { span, body, .. } => self.walk_function(at, *span, body, at.class),
            Stmt::ObjDef { methods, span, .. } => {
                let class = self.defined.get(&(at.file, span.start)).copied();
                for method in methods.iter().filter_map(FuncDefRef::of) {
                    self.walk_function(at, method.span, method.body, class);
                }
            }
            Stmt::Import { .. } | Stmt::Bork { .. } | Stmt::Continue { .. } => {}
        }
    }

    fn walk_function(&mut self, at: At, span: Span, body: &[Stmt], class: Option<usize>) {
        let Some(&id) = self.defined.get(&(at.file, span.start)) else {
            return;
        };
        let Some(&frame) = self.frames.get(&id) else {
            return;
        };
        self.declare_body(at.file, frame, body);
        let class = class.filter(|_| !self.nav.scopes[frame].names.contains_key("self"));
        self.walk_stmts(
            At {
                file: at.file,
                scope: frame,
                class,
            },
            body,
        );
    }

    fn walk_expr(&mut self, at: At, expr: &Expr) {
        match expr {
            Expr::Ident { name, span, res } => {
                let builtin = match res {
                    Res::Builtin(at) => crate::builtins::BUILTINS.get(*at as usize),
                    _ => None,
                };
                let target = builtin
                    .map(Target::Builtin)
                    .or_else(|| self.resolve(at.scope, name));
                if let Some(target) = target {
                    self.occur(at.file, *span, target, false, Some(at.scope));
                }
            }
            Expr::Attr { obj, name, span } => {
                self.walk_expr(at, obj);
                if let Some(target) = self.member(at, obj, name) {
                    if let Some(name_at) = self.tokens[at.file as usize].name_before(span.end, name)
                    {
                        self.occur(at.file, name_at, target, false, None);
                    }
                }
            }
            Expr::Call {
                callee,
                args,
                kwargs,
                ..
            } => {
                self.walk_expr(at, callee);
                for arg in args {
                    self.walk_expr(at, arg);
                }
                let params = self.callee_params(at, callee);
                for (name, value) in kwargs {
                    self.walk_expr(at, value);
                    let param = params
                        .iter()
                        .copied()
                        .find(|p| self.nav.symbols[*p].name == *name);
                    let name_at =
                        self.tokens[at.file as usize].name_before(value.span().start, name);
                    if let (Some(param), Some(name_at)) = (param, name_at) {
                        self.occur(at.file, name_at, Target::Symbol(param), false, None);
                    }
                }
            }
            Expr::SuperCall { method, args, span } => {
                for arg in args {
                    self.walk_expr(at, arg);
                }
                let parent = at.class.and_then(|c| self.nav.symbols[c].parent);
                let target = parent.and_then(|p| self.method_of(p, method));
                let name_at = self.tokens[at.file as usize].name_from(span.start, method);
                if let (Some(target), Some(name_at)) = (target, name_at) {
                    self.occur(at.file, name_at, Target::Symbol(target), false, None);
                }
            }
            Expr::StrInterp { parts, .. } => {
                for part in parts {
                    if let InterpPart::Expr(hole) = part {
                        self.walk_expr(at, hole);
                    }
                }
            }
            Expr::List { items, .. } | Expr::Set { items, .. } => {
                for item in items {
                    self.walk_expr(at, item);
                }
            }
            Expr::Dict { entries, .. } => {
                for (key, value) in entries {
                    self.walk_expr(at, key);
                    self.walk_expr(at, value);
                }
            }
            Expr::Binary { lhs, rhs, .. } => {
                self.walk_expr(at, lhs);
                self.walk_expr(at, rhs);
            }
            Expr::Unary { operand, .. } => self.walk_expr(at, operand),
            Expr::Index { obj, index, .. } => {
                self.walk_expr(at, obj);
                self.walk_expr(at, index);
            }
            Expr::Slice {
                obj,
                start,
                end,
                step,
                ..
            } => {
                self.walk_expr(at, obj);
                for part in [start, end, step].into_iter().flatten() {
                    self.walk_expr(at, part);
                }
            }
            Expr::Ternary {
                cond,
                then,
                otherwise,
                ..
            } => {
                self.walk_expr(at, cond);
                self.walk_expr(at, then);
                self.walk_expr(at, otherwise);
            }
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Str { .. }
            | Expr::Bool { .. }
            | Expr::None { .. } => {}
        }
    }
}
