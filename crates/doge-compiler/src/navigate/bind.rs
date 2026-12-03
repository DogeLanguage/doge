//! Builds a [`Navigation`] in two passes. The first declares every file's
//! top-level names, objects, methods, and parameters, so a use in any file can
//! resolve into any other. The second walks every body: on entering a function
//! it declares the names that body binds (crossing blocks, as hoisting does),
//! then resolves each use against the frames around it.

use std::collections::HashMap;

use super::locate::Tokens;
use super::{ImportOf, Navigation, Occurrence, Scope, Symbol, SymbolKind, Target};
use crate::ast::{Expr, FuncDefRef};
use crate::modules::{Program, ProgramFile};
use crate::symbols::walk_ancestry;
use crate::token::Span;

pub(super) struct Binder<'p> {
    pub(super) program: &'p Program,
    pub(super) nav: Navigation,
    pub(super) tokens: Vec<Tokens>,
    /// The symbol each function or object statement defines, by file and the
    /// statement's start.
    pub(super) defined: HashMap<(u32, u32), usize>,
    /// The body scope of each function or method symbol.
    pub(super) frames: HashMap<usize, usize>,
}

/// Where a body is being walked: its innermost scope, and the object whose
/// method it is (or sits inside), which `self.name` and `super` resolve against.
#[derive(Clone, Copy)]
pub(super) struct At {
    pub(super) file: u32,
    pub(super) scope: usize,
    pub(super) class: Option<usize>,
}

impl<'p> Binder<'p> {
    pub(super) fn run(program: &'p Program) -> Navigation {
        let mut binder = Binder {
            program,
            nav: Navigation::default(),
            tokens: program
                .files
                .iter()
                .map(|f| Tokens::of(&f.path, &f.source))
                .collect(),
            defined: HashMap::new(),
            frames: HashMap::new(),
        };
        for file in &program.files {
            let top = binder.new_scope(None);
            binder.nav.tops.push(top);
            binder.declare_body(file.file_id, top, &file.script.stmts);
        }
        for file in &program.files {
            binder.link_parents(file);
        }
        for file in &program.files {
            let at = At {
                file: file.file_id,
                scope: binder.nav.tops[file.file_id as usize],
                class: None,
            };
            binder.walk_stmts(at, &file.script.stmts);
        }
        binder.nav
    }

    pub(super) fn file(&self, file_id: u32) -> &'p ProgramFile {
        &self.program.files[file_id as usize]
    }

    pub(super) fn new_scope(&mut self, parent: Option<usize>) -> usize {
        self.nav.scopes.push(Scope {
            parent,
            names: HashMap::new(),
        });
        self.nav.scopes.len() - 1
    }

    pub(super) fn occur(
        &mut self,
        file: u32,
        span: Span,
        target: Target,
        definition: bool,
        scope: Option<usize>,
    ) {
        self.nav.occurrences.push(Occurrence {
            file_id: file,
            span,
            target,
            definition,
            scope,
        });
    }

    /// Bind `name` in `scope` at `span`: a new symbol, or another definition of
    /// the one already there (`such x` again, or a parameter redeclared).
    pub(super) fn bind(
        &mut self,
        file: u32,
        scope: usize,
        name: &str,
        span: Span,
        kind: SymbolKind,
    ) -> usize {
        if let Some(&existing) = self.nav.scopes[scope].names.get(name) {
            self.occur(file, span, Target::Symbol(existing), true, Some(scope));
            return existing;
        }
        let source = &self.file(file).source;
        let detail = match kind {
            SymbolKind::Variable => format!("such {name}"),
            _ => name.to_string(),
        };
        let documented = matches!(
            kind,
            SymbolKind::Function | SymbolKind::Object | SymbolKind::Method | SymbolKind::Constant
        );
        let id = self.nav.symbols.len();
        self.nav.symbols.push(Symbol {
            name: name.to_string(),
            kind,
            file_id: file,
            span,
            detail,
            doc: leading_comments(source, span.line).filter(|_| documented),
            owner: None,
            import: None,
            scope,
            params: Vec::new(),
            parent: None,
            methods: Vec::new(),
        });
        self.nav.scopes[scope].names.insert(name.to_string(), id);
        self.occur(file, span, Target::Symbol(id), true, Some(scope));
        id
    }

    /// `class`'s method `name`, nearest ancestor first.
    pub(super) fn method_of(&self, class: usize, name: &str) -> Option<usize> {
        walk_ancestry(
            class,
            |c| self.nav.symbols[c].parent,
            self.nav.symbols.len(),
        )
        .find_map(|c| {
            self.nav.symbols[c]
                .methods
                .iter()
                .copied()
                .find(|m| self.nav.symbols[*m].name == name)
        })
    }

    pub(super) fn resolve(&self, scope: usize, name: &str) -> Option<Target> {
        let mut at = Some(scope);
        while let Some(current) = at {
            if let Some(&id) = self.nav.scopes[current].names.get(name) {
                return Some(Target::Symbol(id));
            }
            at = self.nav.scopes[current].parent;
        }
        crate::builtins::builtin(name).map(Target::Builtin)
    }

    /// What `obj.name` names statically: a module's member, or a method of the
    /// object `self` is.
    pub(super) fn member(&self, at: At, obj: &Expr, name: &str) -> Option<Target> {
        let Expr::Ident { name: base, .. } = obj else {
            return None;
        };
        match self.resolve(at.scope, base) {
            Some(Target::Symbol(id)) => match self.nav.symbols[id].import? {
                ImportOf::Stdlib(module) => {
                    let member = module
                        .funcs
                        .iter()
                        .map(|f| f.name)
                        .chain(module.consts.iter().map(|(n, _)| *n))
                        .find(|member| *member == name)?;
                    Some(Target::StdlibMember(module, member))
                }
                ImportOf::File(file) => {
                    let top = self.nav.tops[file as usize];
                    let id = *self.nav.scopes[top].names.get(name)?;
                    matches!(
                        self.nav.symbols[id].kind,
                        SymbolKind::Function | SymbolKind::Object | SymbolKind::Constant
                    )
                    .then_some(Target::Symbol(id))
                }
            },
            None if base == "self" => self.method_of(at.class?, name).map(Target::Symbol),
            _ => None,
        }
    }

    /// The parameters a keyword argument to `callee` may name: a function's, or
    /// the effective `init`'s of an object.
    pub(super) fn callee_params(&self, at: At, callee: &Expr) -> Vec<usize> {
        let target = match callee {
            Expr::Ident { name, .. } => self.resolve(at.scope, name),
            Expr::Attr { obj, name, .. } => self.member(at, obj, name),
            _ => None,
        };
        let Some(Target::Symbol(id)) = target else {
            return Vec::new();
        };
        let function = match self.nav.symbols[id].kind {
            SymbolKind::Object => self.method_of(id, "init"),
            SymbolKind::Function => Some(id),
            _ => None,
        };
        function
            .map(|f| self.nav.symbols[f].params.clone())
            .unwrap_or_default()
    }
}

/// A function's header as written: `such greet much name, mood = "happy"`.
pub(super) fn function_detail(source: &str, def: &FuncDefRef<'_>) -> String {
    let mut header: Vec<String> = def
        .params
        .params
        .iter()
        .map(|param| match &param.default {
            Some(default) => format!("{} = {}", param.name, source_text(source, default.span())),
            None => param.name.clone(),
        })
        .collect();
    header.extend(def.params.vararg.iter().map(|rest| format!("many {rest}")));
    if header.is_empty() {
        format!("such {}", def.name)
    } else {
        format!("such {} much {}", def.name, header.join(", "))
    }
}

/// The source text `span` covers, or nothing for a span outside `source`.
pub(super) fn source_text(source: &str, span: Span) -> String {
    source
        .get(span.start as usize..span.end as usize)
        .unwrap_or_default()
        .to_string()
}

/// The `#` comment lines directly above 1-based `line`, without the `#`.
fn leading_comments(source: &str, line: u32) -> Option<String> {
    let lines: Vec<&str> = source
        .lines()
        .take((line as usize).saturating_sub(1))
        .collect();
    let comments: Vec<&str> = lines
        .iter()
        .rev()
        .map(|l| l.trim())
        .take_while(|l| l.starts_with('#'))
        .map(|l| {
            let text = l.trim_start_matches('#');
            text.strip_prefix(' ').unwrap_or(text)
        })
        .collect();
    (!comments.is_empty()).then(|| comments.into_iter().rev().collect::<Vec<_>>().join("\n"))
}
