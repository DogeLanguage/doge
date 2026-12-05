//! Name navigation over a loaded [`Program`]: every definition, and every use
//! with what it resolves to. It answers go to definition, find references,
//! document highlights, rename, and hover. It scopes no name itself: every use
//! and binding means what the resolver wrote into the tree (its
//! [`Res`](crate::ast::Res) and each function's [`FrameLayout`](crate::ast::FrameLayout)).
//! It reads unchecked programs too, so an edit in progress still navigates; a
//! use the resolver could not bind simply has no target.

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
    /// An import that binds an `aka` alias, which a rename may change.
    alias: bool,
    /// The frame that binds it; `None` for a method, which no frame binds.
    frame: Option<usize>,
    params: Vec<usize>,
    parent: Option<usize>,
    /// An object's own methods and constants.
    methods: Vec<usize>,
}

/// What an occurrence of a name refers to.
#[derive(Clone, Copy)]
pub enum Target {
    Symbol(usize),
    Builtin(&'static BuiltinFn),
    /// `Error` or a built-in error kind, by name.
    BuiltinClass(&'static str),
    StdlibMember(&'static Module, &'static str),
    /// The module an aliased import names (`nerd` in `so nerd aka n`).
    Module(ImportOf),
}

impl Target {
    fn is(self, other: Target) -> bool {
        match (self, other) {
            (Target::Symbol(a), Target::Symbol(b)) => a == b,
            (Target::Builtin(a), Target::Builtin(b)) => a.name == b.name,
            (Target::BuiltinClass(a), Target::BuiltinClass(b)) => a == b,
            (Target::StdlibMember(a, x), Target::StdlibMember(b, y)) => a.name == b.name && x == y,
            (Target::Module(ImportOf::Stdlib(a)), Target::Module(ImportOf::Stdlib(b))) => {
                a.name == b.name
            }
            (Target::Module(ImportOf::File(a)), Target::Module(ImportOf::File(b))) => a == b,
            _ => false,
        }
    }
}

/// One appearance of a name in a file.
#[derive(Clone, Copy)]
pub struct Occurrence {
    pub file_id: u32,
    pub span: Span,
    pub target: Target,
    pub definition: bool,
    /// Whether it binds or assigns the name rather than only reading it.
    pub write: bool,
    /// The innermost frame a plain name is used in; `None` for a name reached
    /// through `.` or a keyword argument, which no other binding can capture.
    frame: Option<usize>,
}

/// One frame of the resolver's scoping, a file's top level or a function body,
/// and the frame whose names it sees next.
struct Frame {
    parent: Option<usize>,
}

#[derive(Default)]
pub struct Navigation {
    pub symbols: Vec<Symbol>,
    pub occurrences: Vec<Occurrence>,
    frames: Vec<Frame>,
    /// Each file's top-level frame, indexed by file id.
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

    /// Every occurrence in file `file_id` of what the name at byte `offset`
    /// refers to, in source order.
    pub fn highlights(&self, file_id: u32, offset: u32) -> Vec<&Occurrence> {
        let Some(target) = self.at(file_id, offset).map(|o| o.target) else {
            return Vec::new();
        };
        let mut found: Vec<&Occurrence> = self
            .occurrences
            .iter()
            .filter(|o| o.file_id == file_id && o.target.is(target))
            .collect();
        found.sort_by_key(|o| o.span.start);
        found.dedup_by_key(|o| o.span.start);
        found
    }

    /// Whether other files can name `symbol`: a top-level function, object, or
    /// constant through `module.name`, or a parameter of one through a keyword
    /// argument (a constructor's are its `init`'s).
    pub fn is_exported(&self, symbol: usize) -> bool {
        let sym = &self.symbols[symbol];
        match sym.kind {
            SymbolKind::Function | SymbolKind::Object | SymbolKind::Constant => {
                sym.frame == Some(self.tops[sym.file_id as usize])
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
            SymbolKind::Module if !self.symbols[symbol].alias => Some(
                "an import is named after its file or dependency; rename the file or the \
                 dependency instead, or name it with aka",
            ),
            SymbolKind::Constant if self.symbols[symbol].owner.is_some() => Some(
                "a class constant read through an object is found at run time, so doge \
                 cannot find every read to rename",
            ),
            _ => None,
        }
    }

    /// Why renaming `symbol` to `new_name` would break or change the program, if
    /// it would: not a name, a builtin, a built-in class or `self`, a name its frame already binds,
    /// a use of it that a closer binding of `new_name` would capture, or a use
    /// of another `new_name` that it would capture.
    pub fn rename_conflict(&self, symbol: usize, new_name: &str) -> Option<String> {
        if !is_plain_name(new_name) {
            return Some(format!("{new_name} is not a name doge can bind"));
        }
        if builtins::is_builtin(new_name) {
            return Some(format!("{new_name} is a builtin"));
        }
        if crate::symbols::BUILTIN_CLASSES.contains(&new_name) {
            return Some(format!("{new_name} is a built-in class"));
        }
        if new_name == "self" {
            return Some("self is the name of a method's object".to_string());
        }
        let sym = &self.symbols[symbol];
        let home = sym.frame?;
        if self.binds(home, new_name, symbol) {
            return Some(format!("{new_name} is already defined here"));
        }
        for occurrence in self.references(symbol) {
            let Some(used) = occurrence.frame else {
                continue;
            };
            let mut closer = self.chain(used).take_while(|at| *at != home);
            if closer.any(|at| self.binds(at, new_name, symbol)) {
                return Some(format!(
                    "the use on line {} would then mean the other {new_name}",
                    occurrence.span.line
                ));
            }
        }
        self.occurrences.iter().find_map(|occurrence| {
            let (Target::Symbol(other), Some(used)) = (occurrence.target, occurrence.frame) else {
                return None;
            };
            let bound = self.symbols[other].frame?;
            let found = self.chain(used).find(|at| *at == home || *at == bound)?;
            (other != symbol && self.symbols[other].name == new_name && found == home).then(|| {
                format!(
                    "the use of {new_name} on line {} would then mean the renamed {}",
                    occurrence.span.line, sym.name
                )
            })
        })
    }

    /// Whether `frame` binds `name` to a symbol other than `except`.
    fn binds(&self, frame: usize, name: &str, except: usize) -> bool {
        self.symbols
            .iter()
            .enumerate()
            .any(|(id, s)| id != except && s.frame == Some(frame) && s.name == name)
    }

    /// `frame` and every frame whose names it sees, innermost first.
    fn chain(&self, frame: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(frame), |at| self.frames[*at].parent)
    }
}

/// Whether `name` lexes as exactly one identifier: a name, not a keyword.
fn is_plain_name(name: &str) -> bool {
    let lexed = crate::lexer::lex("", name);
    let mut kinds = lexed.tokens.iter().map(|t| &t.kind).filter(|k| {
        !matches!(
            k,
            crate::token::TokenKind::Newline | crate::token::TokenKind::Eof
        )
    });
    lexed.diags.is_empty()
        && matches!(kinds.next(), Some(crate::token::TokenKind::Ident(ident)) if ident == name)
        && kinds.next().is_none()
}
