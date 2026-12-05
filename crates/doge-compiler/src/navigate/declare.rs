//! The declaring half of the binder: the names a body binds, with their ranges,
//! each held where the resolver put it.

use super::bind::{function_detail, slot, source_text, variable_detail, Binder, Binding};
use super::{ImportOf, SymbolKind, Target};
use crate::ast::{for_each_child_block, Expr, FuncDefRef, Res, Stmt};
use crate::modules::ProgramFile;
use crate::symbols::BUILTIN_CLASSES;
use crate::token::Span;

impl Binder<'_> {
    /// Declare every name `stmts` bind in `frame`, crossing blocks but not
    /// another function's body.
    pub(super) fn declare_body(&mut self, file: u32, frame: usize, stmts: &[Stmt]) {
        for stmt in stmts {
            self.declare_stmt(file, frame, stmt);
            for_each_child_block(stmt, &mut |block| self.declare_body(file, frame, block));
        }
    }

    /// Bind `name`, which the resolver put at `res`, in `frame`.
    fn bind_at(
        &mut self,
        file: u32,
        frame: usize,
        res: Res,
        name: &str,
        span: Span,
        kind: SymbolKind,
    ) -> usize {
        let binding = self.binding(file, name, res);
        self.bind(file, binding, Some(frame), name, span, kind)
    }

    fn declare_stmt(&mut self, file: u32, frame: usize, stmt: &Stmt) {
        match stmt {
            Stmt::Decl {
                names,
                rest,
                expr,
                name_spans: spans,
                slots,
                ..
            } => {
                let single = (names.len() == 1 && rest.is_none()).then_some(expr);
                for ((name, at), res) in names.iter().chain(rest).zip(spans).zip(slots) {
                    let id = self.bind_at(file, frame, *res, name, *at, SymbolKind::Variable);
                    if let Some(value @ Expr::Lambda { .. }) = single {
                        let source = &self.file(file).source;
                        self.nav.symbols[id].detail = variable_detail(source, name, Some(value));
                    }
                }
            }
            Stmt::For {
                vars: names,
                rest,
                var_spans: spans,
                slots,
                ..
            } => {
                for ((name, at), res) in names.iter().chain(rest).zip(spans).zip(slots) {
                    self.bind_at(file, frame, *res, name, *at, SymbolKind::Variable);
                }
            }
            Stmt::ConstDecl {
                name,
                expr,
                span,
                slot,
            } => {
                if let Some(at) = self.tokens[file as usize].name_from(span.start, name) {
                    let id = self.bind_at(file, frame, *slot, name, at, SymbolKind::Constant);
                    let value = source_text(&self.file(file).source, expr.span());
                    self.nav.symbols[id].detail = format!("so {name} = {value}");
                }
            }
            Stmt::Try { catch, .. } => {
                let Some(catch) = catch else { return };
                if let Some(name) = &catch.name {
                    self.bind_at(
                        file,
                        frame,
                        catch.slot,
                        name,
                        catch.span,
                        SymbolKind::Variable,
                    );
                }
            }
            Stmt::Import {
                module,
                path,
                alias,
                span,
            } => {
                let at = match alias {
                    Some(alias) => Some(alias.span),
                    None if path.is_some() => self.tokens[file as usize].string_from(span.start),
                    None => self.tokens[file as usize].name_from(span.start, module),
                };
                let Some(at) = at else { return };
                let id = self.declare_import(file, frame, module, at, *span);
                self.nav.symbols[id].alias = alias.is_some();
                if let (Some(alias), None) = (alias, path) {
                    let named = self.tokens[file as usize].name_from(span.start, &alias.of);
                    if let (Some(at), Some(import)) = (named, self.nav.symbols[id].import) {
                        self.record(file, at, Target::Module(import), false, false, None);
                    }
                }
            }
            Stmt::FuncDef { .. } => {
                if let Some(def) = FuncDefRef::of(stmt) {
                    self.declare_function(file, frame, def, None);
                }
            }
            Stmt::ObjDef {
                name,
                parent,
                methods,
                consts,
                span,
            } => {
                let Some(at) = self.tokens[file as usize].name_from(span.start, name) else {
                    return;
                };
                let id = self.bind_at(file, frame, Res::Class, name, at, SymbolKind::Object);
                self.defined.insert((file, span.start), id);
                self.nav.symbols[id].detail = match parent {
                    Some(parent) => format!("many {name} much {parent}"),
                    None => format!("many {name}"),
                };
                for method in methods.iter().filter_map(FuncDefRef::of) {
                    if let Some(m) = self.declare_function(file, frame, method, Some(id)) {
                        self.nav.symbols[id].methods.push(m);
                    }
                }
                for constant in consts {
                    if let Some(c) = self.declare_class_const(file, constant, id) {
                        self.nav.symbols[id].methods.push(c);
                    }
                }
            }
            Stmt::Assign { .. }
            | Stmt::Bark { .. }
            | Stmt::If { .. }
            | Stmt::While { .. }
            | Stmt::Return { .. }
            | Stmt::Bonk { .. }
            | Stmt::Amaze { .. }
            | Stmt::Bork { .. }
            | Stmt::Continue { .. }
            | Stmt::ExprStmt { .. } => {}
        }
    }

    fn declare_import(
        &mut self,
        file: u32,
        frame: usize,
        module: &str,
        at: Span,
        span: Span,
    ) -> usize {
        let id = self.bind_at(file, frame, Res::Module, module, at, SymbolKind::Module);
        let program_file = self.file(file);
        let import = program_file
            .stdlib_imports
            .iter()
            .find(|(name, _)| name == module)
            .map(|(_, m)| ImportOf::Stdlib(m))
            .or_else(|| {
                program_file
                    .user_imports
                    .iter()
                    .find(|(name, _)| name == module)
                    .map(|(_, target)| ImportOf::File(*target))
            });
        let symbol = &mut self.nav.symbols[id];
        symbol.import = import;
        symbol.detail = source_text(&program_file.source, span);
        id
    }

    /// Declare a `so NAME = e` constant of `class`, reached through the class or
    /// an instance, never bound by a frame.
    fn declare_class_const(&mut self, file: u32, constant: &Stmt, class: usize) -> Option<usize> {
        let Stmt::ConstDecl {
            name, expr, span, ..
        } = constant
        else {
            return None;
        };
        let at = self.tokens[file as usize].name_from(span.start, name)?;
        let id = self.bind(file, None, None, name, at, SymbolKind::Constant);
        let value = source_text(&self.file(file).source, expr.span());
        let symbol = &mut self.nav.symbols[id];
        symbol.owner = Some(class);
        symbol.detail = format!("so {name} = {value}");
        Some(id)
    }

    /// Declare a function, or a method of `class`: its name where the resolver
    /// binds it (a method's nowhere: it is reached through `self.` or
    /// `super.`), its body's frame, and its parameters in that frame. A
    /// method's frame, like the resolver's, sees only the file's top level.
    fn declare_function(
        &mut self,
        file: u32,
        frame: usize,
        def: FuncDefRef<'_>,
        class: Option<usize>,
    ) -> Option<usize> {
        let at = self.tokens[file as usize].name_from(def.span.start, def.name)?;
        let id = match class {
            Some(class) => {
                let id = self.bind(file, None, None, def.name, at, SymbolKind::Method);
                self.nav.symbols[id].owner = Some(class);
                id
            }
            None => self.bind_at(
                file,
                frame,
                def.frame.binds,
                def.name,
                at,
                SymbolKind::Function,
            ),
        };
        let parent = match class {
            Some(_) => self.nav.tops[file as usize],
            None => frame,
        };
        let body = self.new_frame(Some(parent));
        self.defined.insert((file, def.span.start), id);
        self.bodies.insert(id, body);
        if let Some(itself) = slot(body, def.frame.itself) {
            self.bindings.entry(itself).or_insert(id);
        }
        let mut bound = def.frame.params.iter();
        if let Some(class) = class {
            if let Some(receiver) = bound.next().and_then(|res| slot(body, *res)) {
                self.receivers.insert(receiver, class);
            }
        }
        let mut params: Vec<(String, Span)> = def
            .params
            .params
            .iter()
            .map(|p| (p.name.clone(), p.span))
            .collect();
        if let Some(rest) = &def.params.vararg {
            if let Some(span) = self.tokens[file as usize].name_from(at.end, rest) {
                params.push((rest.clone(), span));
            }
        }
        let detail = function_detail(&self.file(file).source, &def);
        for ((name, span), res) in params.into_iter().zip(bound) {
            let binding = slot(body, *res);
            let param = self.bind(
                file,
                binding,
                Some(body),
                &name,
                span,
                SymbolKind::Parameter,
            );
            self.nav.symbols[param].owner = Some(id);
            self.nav.symbols[id].params.push(param);
        }
        self.nav.symbols[id].detail = detail;
        Some(id)
    }

    /// Resolve each object's `much Parent` to the object of that name in the
    /// same file, the only place a parent may live, or else a built-in class.
    pub(super) fn link_parents(&mut self, file: &ProgramFile) {
        for stmt in &file.script.stmts {
            let Stmt::ObjDef {
                parent: Some(parent),
                span,
                ..
            } = stmt
            else {
                continue;
            };
            let Some(&child) = self.defined.get(&(file.file_id, span.start)) else {
                continue;
            };
            let at = Some(parent.name_span());
            let home = match (&parent.module, parent.module_span()) {
                (Some(module), Some(module_at)) => {
                    let import = Binding::Named {
                        file: file.file_id,
                        name: module.clone(),
                    };
                    if let Some(&import) = self.bindings.get(&import) {
                        let target = Target::Symbol(import);
                        self.record(file.file_id, module_at, target, false, false, None);
                    }
                    let found = file.user_imports.iter().find(|(name, _)| name == module);
                    let Some(&(_, target)) = found else {
                        continue;
                    };
                    target
                }
                _ => file.file_id,
            };
            let named = Binding::Named {
                file: home,
                name: parent.name.clone(),
            };
            let Some(&parent_id) = self.bindings.get(&named) else {
                let builtin = BUILTIN_CLASSES
                    .into_iter()
                    .find(|class| parent.module.is_none() && *class == parent.name);
                if let (Some(class), Some(at)) = (builtin, at) {
                    let target = Target::BuiltinClass(class);
                    self.record(file.file_id, at, target, false, false, None);
                }
                continue;
            };
            if self.nav.symbols[parent_id].kind != SymbolKind::Object {
                continue;
            }
            self.nav.symbols[child].parent = Some(parent_id);
            if let Some(at) = at {
                let parent = Target::Symbol(parent_id);
                self.record(file.file_id, at, parent, false, false, None);
            }
        }
    }
}
