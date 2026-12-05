//! The parts of a class and an import beyond their names: a class's parent and
//! constants, an import's alias.

use super::Stmt;
use crate::token::Span;

/// The `aka` part of an import: what the import names before the alias (a bare
/// module name, or a path import's stem) and where the alias is written.
#[derive(Debug, Clone, PartialEq)]
pub struct Alias {
    pub of: String,
    pub span: Span,
}

/// The name of the global that holds class `class`'s constant `name`: no
/// variable can take it, since it holds a `.`.
pub fn class_const_key(class: &str, name: &str) -> String {
    format!("{class}.{name}")
}

/// The module an import names, before any alias: what `so` resolves.
pub fn imported_name<'a>(module: &'a str, alias: Option<&'a Alias>) -> &'a str {
    alias.map_or(module, |alias| &alias.of)
}

/// A class's `much` parent: a class the file defines (or a built-in one), or
/// `module.Class` from an imported user module. `span` covers the whole name.
#[derive(Debug, Clone, PartialEq)]
pub struct Parent {
    pub module: Option<String>,
    pub name: String,
    pub span: Span,
}

impl Parent {
    /// A parent the file itself (or the language) defines.
    pub fn named(name: &str) -> Parent {
        Parent {
            module: None,
            name: name.to_string(),
            span: Span::default(),
        }
    }

    /// Where the class's own name is written: the end of [`Parent::span`].
    pub fn name_span(&self) -> Span {
        let chars = self.name.chars().count() as u32;
        Span {
            start: self.span.end - self.name.len() as u32,
            col: self.span.end_col - chars,
            line: self.span.end_line,
            ..self.span
        }
    }

    /// Where the module of a `module.Class` parent is written.
    pub fn module_span(&self) -> Option<Span> {
        let module = self.module.as_ref()?;
        let chars = module.chars().count() as u32;
        Some(Span {
            end: self.span.start + module.len() as u32,
            end_col: self.span.col + chars,
            end_line: self.span.line,
            ..self.span
        })
    }
}

impl std::fmt::Display for Parent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.module {
            Some(module) => write!(f, "{module}.{}", self.name),
            None => f.write_str(&self.name),
        }
    }
}

/// Class `class`'s constants `consts` as the statements that bind them: each a
/// `so` of the global [`class_const_key`] names.
pub fn class_const_decls(class: &str, consts: &[Stmt]) -> Vec<Stmt> {
    consts
        .iter()
        .filter_map(|constant| match constant {
            Stmt::ConstDecl {
                name,
                expr,
                span,
                slot,
            } => Some(Stmt::ConstDecl {
                name: class_const_key(class, name),
                expr: expr.clone(),
                span: *span,
                slot: *slot,
            }),
            _ => None,
        })
        .collect()
}
