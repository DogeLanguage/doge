//! The declaring half of the binder: the names a body binds, with their ranges.

use super::bind::{function_detail, source_text, Binder};
use super::{ImportOf, SymbolKind, Target};
use crate::ast::{for_each_child_block, FuncDefRef, Stmt};
use crate::modules::ProgramFile;
use crate::token::Span;

impl Binder<'_> {
    /// Declare every name `stmts` binds in `scope`, crossing blocks but not
    /// another function's body.
    pub(super) fn declare_body(&mut self, file: u32, scope: usize, stmts: &[Stmt]) {
        for stmt in stmts {
            self.declare_stmt(file, scope, stmt);
            for_each_child_block(stmt, &mut |block| self.declare_body(file, scope, block));
        }
    }

    fn declare_stmt(&mut self, file: u32, scope: usize, stmt: &Stmt) {
        match stmt {
            Stmt::Decl {
                names, rest, span, ..
            }
            | Stmt::For {
                vars: names,
                rest,
                span,
                ..
            } => {
                let mut from = span.start;
                for name in names.iter().chain(rest) {
                    if let Some(at) = self.tokens[file as usize].name_from(from, name) {
                        self.bind(file, scope, name, at, SymbolKind::Variable);
                        from = at.end;
                    }
                }
            }
            Stmt::ConstDecl { name, expr, span } => {
                if let Some(at) = self.tokens[file as usize].name_from(span.start, name) {
                    let id = self.bind(file, scope, name, at, SymbolKind::Constant);
                    let value = source_text(&self.file(file).source, expr.span());
                    self.nav.symbols[id].detail = format!("so {name} = {value}");
                }
            }
            Stmt::Try { err_name, span, .. } => {
                if let Some(at) = self.tokens[file as usize].caught_name(*span, err_name) {
                    self.bind(file, scope, err_name, at, SymbolKind::Variable);
                }
            }
            Stmt::Import { module, path, span } => {
                self.declare_import(file, scope, module, path.is_some(), *span)
            }
            Stmt::FuncDef { .. } => {
                if let Some(def) = FuncDefRef::of(stmt) {
                    self.declare_function(file, scope, def, SymbolKind::Function, None);
                }
            }
            Stmt::ObjDef {
                name,
                parent,
                methods,
                span,
            } => {
                let Some(at) = self.tokens[file as usize].name_from(span.start, name) else {
                    return;
                };
                let id = self.bind(file, scope, name, at, SymbolKind::Object);
                self.defined.insert((file, span.start), id);
                self.nav.symbols[id].detail = match parent {
                    Some(parent) => format!("many {name} much {parent}"),
                    None => format!("many {name}"),
                };
                for method in methods.iter().filter_map(FuncDefRef::of) {
                    if let Some(m) =
                        self.declare_function(file, scope, method, SymbolKind::Method, Some(id))
                    {
                        self.nav.symbols[id].methods.push(m);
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

    fn declare_import(&mut self, file: u32, scope: usize, module: &str, by_path: bool, span: Span) {
        let tokens = &self.tokens[file as usize];
        let at = if by_path {
            tokens.string_from(span.start)
        } else {
            tokens.name_from(span.start, module)
        };
        let Some(at) = at else {
            return;
        };
        let id = self.bind(file, scope, module, at, SymbolKind::Module);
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
    }

    /// Declare a function or method: its name in `scope` (a method's in no
    /// scope: it is reached through `self.` or `super.`), its body's frame, and
    /// its parameters in that frame.
    fn declare_function(
        &mut self,
        file: u32,
        scope: usize,
        def: FuncDefRef<'_>,
        kind: SymbolKind,
        class: Option<usize>,
    ) -> Option<usize> {
        let at = self.tokens[file as usize].name_from(def.span.start, def.name)?;
        let frame = self.new_scope(Some(scope));
        let id = match kind {
            SymbolKind::Method => {
                let method_scope = self.new_scope(None);
                let id = self.bind(file, method_scope, def.name, at, kind);
                self.nav.symbols[id].owner = class;
                id
            }
            _ => self.bind(file, scope, def.name, at, kind),
        };
        self.defined.insert((file, def.span.start), id);
        self.frames.insert(id, frame);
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
        for (name, span) in params {
            let param = self.bind(file, frame, &name, span, SymbolKind::Parameter);
            self.nav.symbols[param].owner = Some(id);
            self.nav.symbols[id].params.push(param);
        }
        self.nav.symbols[id].detail = detail;
        Some(id)
    }

    /// Resolve each object's `much Parent` to the object of that name in the
    /// same file, the only place a parent may live.
    pub(super) fn link_parents(&mut self, file: &ProgramFile) {
        let top = self.nav.tops[file.file_id as usize];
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
            let Some(&parent_id) = self.nav.scopes[top].names.get(parent) else {
                continue;
            };
            if self.nav.symbols[parent_id].kind != SymbolKind::Object {
                continue;
            }
            self.nav.symbols[child].parent = Some(parent_id);
            let after = self.nav.symbols[child].span.end;
            if let Some(at) = self.tokens[file.file_id as usize].name_from(after, parent) {
                self.occur(file.file_id, at, Target::Symbol(parent_id), false, None);
            }
        }
    }
}
