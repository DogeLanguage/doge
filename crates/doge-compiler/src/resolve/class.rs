//! A class definition: its constants, bound where it is defined, and its
//! methods, each in a frame of its own.

use super::walk::{Def, Walk};
use crate::ast::{Res, Stmt};

impl Walk<'_> {
    /// `many Name [much Parent]: …`.
    pub(super) fn object(&mut self, stmt: &mut Stmt) {
        let Stmt::ObjDef {
            name,
            parent,
            methods,
            consts,
            span,
        } = stmt
        else {
            return;
        };
        self.declare(name, *span, false);
        self.flow.declared.insert(name.clone());
        if let Some(module) = parent.as_ref().and_then(|p| p.module.as_ref()) {
            self.names.usage.imports.insert(module.clone());
        }
        self.const_class = Some(name.clone());
        self.class_consts(name, consts);
        self.const_class = None;
        self.class = Some(name.clone());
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
        self.class = None;
    }

    /// Class `class`'s constants: each value is computed where the class is
    /// defined, into a global of the file.
    fn class_consts(&mut self, class: &str, consts: &mut [Stmt]) {
        for constant in consts {
            if let Stmt::ConstDecl {
                name, expr, slot, ..
            } = constant
            {
                self.expr(expr);
                let key = crate::ast::class_const_key(class, name);
                *slot = self.globals.res(&key).unwrap_or_default();
            }
        }
    }
}
