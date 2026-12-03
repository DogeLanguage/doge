//! Name navigation over a loaded [`Program`]: every definition, and every use
//! with what it resolves to. It answers go to definition, find references,
//! rename, and hover, and scopes names exactly as the resolver does: a
//! function's own and enclosing frames, then the file's top-level names, then
//! the builtins. It reads unchecked programs too, so an edit in progress still
//! navigates; a use it cannot resolve simply has no target.

use std::collections::HashMap;

use crate::builtins::{self, BuiltinFn};
use crate::modules::Program;
use crate::stdlib::Module;
use crate::token::Span;

mod bind;
mod declare;
mod docs;
mod hover;
mod locate;
mod outline;
#[cfg(test)]
mod tests;
mod walk;

pub use hover::hover;
pub use outline::{outline, OutlineItem};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Object,
    Method,
    Parameter,
    Variable,
    Constant,
    Module,
}

/// What an import binds.
#[derive(Clone, Copy)]
pub enum ImportOf {
    Stdlib(&'static Module),
    File(u32),
}

/// One named thing a program defines.
#[derive(Clone)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub file_id: u32,
    /// The defining occurrence of the name.
    pub span: Span,
    /// The Doge text that declares it, such as `such greet much name`.
    pub detail: String,
    /// The `#` comment lines directly above its definition.
    pub doc: Option<String>,
    /// The function or object it belongs to: a parameter's function, a
    /// method's object.
    pub owner: Option<usize>,
    pub import: Option<ImportOf>,
    scope: usize,
    params: Vec<usize>,
    parent: Option<usize>,
    methods: Vec<usize>,
}

/// What an occurrence of a name refers to.
#[derive(Clone, Copy)]
pub enum Target {
    Symbol(usize),
    Builtin(&'static BuiltinFn),
    StdlibMember(&'static Module, &'static str),
}

/// One appearance of a name in a file.
#[derive(Clone, Copy)]
pub struct Occurrence {
    pub file_id: u32,
    pub span: Span,
    pub target: Target,
    pub definition: bool,
    /// The innermost scope a plain name was looked up in; `None` for a name
    /// reached through `.` or a keyword argument, which no local can capture.
    scope: Option<usize>,
}

/// A frame of names: a file's top level, or one function body.
#[derive(Default)]
struct Scope {
    parent: Option<usize>,
    names: HashMap<String, usize>,
}

#[derive(Default)]
pub struct Navigation {
    pub symbols: Vec<Symbol>,
    pub occurrences: Vec<Occurrence>,
    scopes: Vec<Scope>,
    /// Each file's top-level scope, indexed by file id.
    tops: Vec<usize>,
}

impl Navigation {
    pub fn build(program: &Program) -> Navigation {
        bind::Binder::run(program)
    }

    /// The occurrence covering byte `offset` of file `file_id`; a cursor just
    /// past a name still counts as on it.
    pub fn at(&self, file_id: u32, offset: u32) -> Option<&Occurrence> {
        self.occurrences
            .iter()
            .filter(|o| o.file_id == file_id && o.span.start <= offset && offset <= o.span.end)
            .min_by_key(|o| o.span.end - o.span.start)
    }

    /// Every occurrence of `symbol`, its definitions included, in file order.
    pub fn references(&self, symbol: usize) -> Vec<&Occurrence> {
        let mut found: Vec<&Occurrence> = self
            .occurrences
            .iter()
            .filter(|o| matches!(o.target, Target::Symbol(s) if s == symbol))
            .collect();
        found.sort_by_key(|o| (o.file_id, o.span.start));
        found.dedup_by_key(|o| (o.file_id, o.span.start));
        found
    }

    /// Whether other files can name `symbol`: a top-level function, object, or
    /// constant through `module.name`, or a parameter of one through a keyword
    /// argument (a constructor's are its `init`'s).
    pub fn is_exported(&self, symbol: usize) -> bool {
        let sym = &self.symbols[symbol];
        match sym.kind {
            SymbolKind::Function | SymbolKind::Object | SymbolKind::Constant => {
                sym.scope == self.tops[sym.file_id as usize]
            }
            SymbolKind::Parameter => sym.owner.is_some_and(|owner| {
                let owner_sym = &self.symbols[owner];
                match owner_sym.kind {
                    SymbolKind::Method => owner_sym.name == "init",
                    _ => self.is_exported(owner),
                }
            }),
            SymbolKind::Method | SymbolKind::Variable | SymbolKind::Module => false,
        }
    }

    /// Why `symbol` cannot be renamed, if it cannot.
    pub fn rename_refusal(&self, symbol: usize) -> Option<&'static str> {
        match self.symbols[symbol].kind {
            SymbolKind::Method => Some(
                "a method is found at run time on whatever value it is called on, so doge \
                 cannot find every call to rename",
            ),
            SymbolKind::Module => Some(
                "an import is named after its file or dependency; rename the file or the \
                 dependency instead",
            ),
            _ => None,
        }
    }

    /// Why renaming `symbol` to `new_name` would break or change the program, if
    /// it would: not a name, a builtin, a name its scope already binds, or a use
    /// that a closer binding of `new_name` would capture.
    pub fn rename_conflict(&self, symbol: usize, new_name: &str) -> Option<String> {
        if !is_plain_name(new_name) {
            return Some(format!("{new_name} is not a name doge can bind"));
        }
        if builtins::is_builtin(new_name) {
            return Some(format!("{new_name} is a builtin"));
        }
        let sym = &self.symbols[symbol];
        if self.scopes[sym.scope].names.contains_key(new_name) {
            return Some(format!("{new_name} is already defined here"));
        }
        for occurrence in self.references(symbol) {
            let mut scope = occurrence.scope;
            while let Some(at) = scope.filter(|at| *at != sym.scope) {
                if self.scopes[at].names.contains_key(new_name) {
                    return Some(format!(
                        "the use on line {} would then mean the other {new_name}",
                        occurrence.span.line
                    ));
                }
                scope = self.scopes[at].parent;
            }
        }
        None
    }
}

/// Whether `name` lexes as exactly one identifier: a name, not a keyword.
fn is_plain_name(name: &str) -> bool {
    match crate::lexer::lex("", name) {
        Ok(tokens) => {
            let mut kinds = tokens.iter().map(|t| &t.kind).filter(|k| {
                !matches!(
                    k,
                    crate::token::TokenKind::Newline | crate::token::TokenKind::Eof
                )
            });
            matches!(kinds.next(), Some(crate::token::TokenKind::Ident(ident)) if ident == name)
                && kinds.next().is_none()
        }
        Err(_) => false,
    }
}
