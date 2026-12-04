//! How the walk looks a name up: as a read, a write, or a binding, against the
//! frames around it and the file's top level, and what it records on the way:
//! unknown names, declarations, and usage.

use super::walk::Walk;
use super::{Declaration, Unknown};
use crate::ast::{stmt_bindings, Expr, Res, Stmt};
use crate::builtins::{is_builtin, BUILTINS};
use crate::token::Span;

impl Walk<'_> {
    /// An assignment target: a name is resolved as the variable it writes (a
    /// builtin of the same name is not one); an item's or field's object is read.
    pub(super) fn target(&mut self, target: &mut Expr, augmented: bool) {
        let Expr::Ident { name, span, res } = target else {
            return self.expr(target);
        };
        *res = self.lookup(name, *span, true, augmented);
    }

    /// A name read as a value.
    pub(super) fn read(&mut self, name: &str, span: Span) -> Res {
        self.lookup(name, span, false, true)
    }

    /// `name`, used at `span`, written (`write`) or read as a value (`read`) or
    /// both, as the innermost frame or the file's top level binds it.
    fn lookup(&mut self, name: &str, span: Span, write: bool, read: bool) -> Res {
        if !self.in_scope(name, write) {
            self.unknown(span);
        }
        let res = match self.frames.last().and_then(|frame| frame.res(name)) {
            Some(found) => found,
            None => self.global(name, write),
        };
        self.note(name, res, read);
        res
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
    pub(super) fn binding(&self, name: &str) -> Res {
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
    pub(super) fn bind<'n>(&mut self, names: impl Iterator<Item = &'n String>) -> Vec<Res> {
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
    pub(super) fn declare_variables(&mut self, stmt: &Stmt) {
        for (name, span) in stmt_bindings(stmt) {
            self.declare(name, span, true);
        }
    }

    pub(super) fn declare(&mut self, name: &str, span: Span, variable: bool) {
        self.names.declarations.push(Declaration {
            name: name.to_string(),
            span,
            owner: self.flow.owners.last().copied(),
            variable,
        });
    }
}
