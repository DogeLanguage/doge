//! How the walk looks a name up: as a read, a write, or a binding, against the
//! frames around it and the file's top level, and what it records on the way:
//! unknown names, declarations, and usage.

use super::walk::Walk;
use super::{Block, Declaration, Unknown};
use crate::ast::{stmt_bindings, Expr, Res, Stmt};
use crate::builtins::{is_builtin, BUILTINS};
use crate::symbols::BUILTIN_CLASSES;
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
            self.unknown(name, span);
        }
        let outside = self.outside_block(name);
        let res = match self.frames.last() {
            Some(frame) if !(outside && frame.block_only(name)) => frame.res(name),
            _ => None,
        };
        let res = res.unwrap_or_else(|| self.global(name, write, outside));
        self.note(name, res, read);
        res
    }

    /// Whether `name` is a builtin's or a built-in class's, used outside the
    /// loop or handler that binds it: there the builtin is in reach again.
    pub(super) fn outside_block(&self, name: &str) -> bool {
        let builtin = is_builtin(name) || BUILTIN_CLASSES.contains(&name);
        builtin && !self.flow.declared.contains(name)
    }

    /// A name no function frame binds, as the file's top level means it: a
    /// top-level function, a global variable, an object, a module, or else a
    /// builtin. A write never means a builtin, and a builtin's name used
    /// `outside` the top-level loop or handler binding it means the builtin.
    fn global(&self, name: &str, write: bool, outside: bool) -> Res {
        let table = self.index.file(self.file_id);
        let in_reach = !(outside && self.globals.block_only(name));
        if let Some(res) = self.globals.res(name).filter(|_| in_reach) {
            return match res {
                Res::Function(slot) if !table.funcs.contains_key(name) => Res::Global(slot),
                other => other,
            };
        }
        if self.index.class_named(self.file_id, name).is_some() {
            return Res::Class;
        }
        if table.stdlib_imports.contains_key(name) || table.user_imports.contains_key(name) {
            return Res::Module;
        }
        match BUILTINS.iter().position(|b| b.name == name) {
            Some(at) if !write => Res::Builtin(at as u32),
            _ => Res::Unresolved,
        }
    }

    /// Where a binding statement here puts `name`: the innermost function's
    /// frame, else the file's globals.
    pub(super) fn binding(&self, name: &str) -> Res {
        match self.frames.last() {
            Some(frame) => frame.res(name).unwrap_or_default(),
            None => self.globals.res(name).unwrap_or_default(),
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

    /// Whether the declare-before-use rule sees `name` here. A builtin is
    /// readable until a binding of the scope shadows it, and only a declared name
    /// is writable. A function sees every global of its file, except where a
    /// name of its own frame, such as a loop variable outside its loop, hides it.
    fn in_scope(&self, name: &str, write: bool) -> bool {
        let builtin = is_builtin(name) || BUILTIN_CLASSES.contains(&name);
        if self.flow.declared.contains(name) || (!write && builtin) {
            return true;
        }
        let framed = self
            .frames
            .last()
            .is_some_and(|frame| frame.res(name).is_some());
        self.flow.in_function && !framed && self.visible.contains(name)
    }

    fn unknown(&mut self, name: &str, span: Span) {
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
            class_const: self.const_class.as_ref().map(|class| {
                let own = self
                    .index
                    .class_in(self.file_id, class)
                    .is_some_and(|c| c.consts.iter().any(|constant| constant == name));
                (class.clone(), own)
            }),
        };
        self.names.unknown.insert(span.start, unknown);
    }

    /// Record the variables `stmt` binds itself, where it starts. A loop's
    /// variables and a handler's error name live in that statement.
    pub(super) fn declare_variables(&mut self, stmt: &Stmt) {
        let scoped = match stmt {
            Stmt::For { .. } => Some(Block::Loop),
            Stmt::Try { .. } => Some(Block::Handler),
            _ => None,
        };
        for (name, span) in stmt_bindings(stmt) {
            self.record(name, span, true, scoped);
        }
    }

    pub(super) fn declare(&mut self, name: &str, span: Span, variable: bool) {
        self.record(name, span, variable, None);
    }

    pub(super) fn record(&mut self, name: &str, span: Span, variable: bool, scoped: Option<Block>) {
        self.names.declarations.push(Declaration {
            name: name.to_string(),
            span,
            owner: self.flow.owners.last().copied(),
            variable,
            scoped,
        });
    }
}
