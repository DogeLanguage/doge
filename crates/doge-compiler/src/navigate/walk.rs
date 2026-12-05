//! The resolving half of the binder: every use in a body, as the resolver
//! bound it.

use super::bind::{At, Binder};
use super::Target;
use crate::ast::{for_each_child_block, Expr, FuncDefRef, InterpPart, Res, Stmt};
use crate::symbols::BUILTIN_CLASSES;
use crate::token::Span;

impl<'p> Binder<'p> {
    pub(super) fn walk_stmts(&mut self, at: At, stmts: &'p [Stmt]) {
        for stmt in stmts {
            self.walk_stmt(at, stmt);
        }
    }

    fn walk_stmt(&mut self, at: At, stmt: &'p Stmt) {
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
                self.walk_expr(at, expr);
                for target in targets.iter().chain(rest) {
                    match target {
                        Expr::Ident { name, span, res } => {
                            self.walk_name(at, name, *span, *res, true)
                        }
                        _ => self.walk_expr(at, target),
                    }
                }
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
            Stmt::Try { .. } => {
                for_each_child_block(stmt, &mut |block| self.walk_stmts(at, block));
            }
            Stmt::FuncDef { .. } => {
                if let Some(def) = FuncDefRef::of(stmt) {
                    self.walk_function(at, def, at.class);
                }
            }
            Stmt::ObjDef { methods, span, .. } => {
                let class = self.defined.get(&(at.file, span.start)).copied();
                for method in methods.iter().filter_map(FuncDefRef::of) {
                    self.walk_function(at, method, class);
                }
            }
            Stmt::Import { .. } | Stmt::Bork { .. } | Stmt::Continue { .. } => {}
        }
    }

    fn walk_function(&mut self, at: At, def: FuncDefRef<'p>, class: Option<usize>) {
        let Some(&id) = self.defined.get(&(at.file, def.span.start)) else {
            return;
        };
        let Some(&frame) = self.bodies.get(&id) else {
            return;
        };
        self.stack.push((frame, def.frame));
        self.declare_body(at.file, frame, def.body);
        let inner = At {
            file: at.file,
            frame,
            class,
        };
        self.walk_stmts(inner, def.body);
        self.stack.pop();
    }

    /// A plain name use, written (`write`) or read, as the resolver bound it.
    fn walk_name(&mut self, at: At, name: &str, span: Span, res: Res, write: bool) {
        let target = match res {
            Res::Builtin(index) => crate::builtins::BUILTINS
                .get(index as usize)
                .map(Target::Builtin),
            _ => self
                .symbol(at.file, name, res)
                .map(Target::Symbol)
                .or_else(|| {
                    let builtin = BUILTIN_CLASSES.into_iter().find(|class| *class == name);
                    builtin
                        .filter(|_| res == Res::Class)
                        .map(Target::BuiltinClass)
                }),
        };
        if let Some(target) = target {
            self.record(at.file, span, target, false, write, Some(at.frame));
        }
    }

    fn walk_expr(&mut self, at: At, expr: &Expr) {
        match expr {
            Expr::Ident { name, span, res } => self.walk_name(at, name, *span, *res, false),
            Expr::Attr { obj, name, span } => {
                self.walk_expr(at, obj);
                if let Some(target) = self.member(at, obj, name) {
                    if let Some(name_at) = self.tokens[at.file as usize].name_before(span.end, name)
                    {
                        self.occur(at, name_at, target);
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
                        self.occur(at, name_at, Target::Symbol(param));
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
                    self.occur(at, name_at, Target::Symbol(target));
                }
            }
            Expr::StrInterp { parts, .. } => {
                for part in parts {
                    if let InterpPart::Expr(hole, _) = part {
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
