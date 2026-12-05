//! Builds a [`Navigation`] from what the resolver wrote into each file's tree,
//! in two passes. The first declares every file's top-level names, objects,
//! methods, and parameters, so a use in any file can resolve into any other.
//! The second walks every body: on entering a function it declares the names
//! that body binds, then turns each use's [`Res`] into the symbol it binds to,
//! following a captured cell out to the frame that owns it.

use std::collections::HashMap;

use super::locate::Tokens;
use super::{Frame, ImportOf, Navigation, Occurrence, Symbol, SymbolKind, Target};
use crate::ast::{Expr, FrameLayout, FuncDefRef, Res};
use crate::modules::{Program, ProgramFile};
use crate::symbols::walk_ancestry;
use crate::token::Span;

/// Where a name lives, as the resolver placed it: a slot of one function
/// frame, a slot of a file's globals, or an object or import of a file's top
/// level, which the resolver finds by name.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Binding {
    Slot {
        frame: usize,
        cell: bool,
        index: u32,
    },
    Global {
        file: u32,
        slot: u32,
    },
    Named {
        file: u32,
        name: String,
    },
}

pub(super) struct Binder<'p> {
    pub(super) program: &'p Program,
    pub(super) nav: Navigation,
    pub(super) tokens: Vec<Tokens>,
    /// The symbol each function or object statement defines, by file and the
    /// statement's start.
    pub(super) defined: HashMap<(u32, u32), usize>,
    /// The body frame of each function or method symbol.
    pub(super) bodies: HashMap<usize, usize>,
    /// The symbol each binding holds.
    pub(super) bindings: HashMap<Binding, usize>,
    /// The object each method's `self` binding is an instance of.
    pub(super) receivers: HashMap<Binding, usize>,
    /// The function frames around the walk, innermost last, each with its
    /// layout.
    pub(super) stack: Vec<(usize, &'p FrameLayout)>,
}

/// Where a body is being walked: its file, its innermost frame, and the object
/// whose method it is (or sits inside), which `super` resolves against.
#[derive(Clone, Copy)]
pub(super) struct At {
    pub(super) file: u32,
    pub(super) frame: usize,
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
            bodies: HashMap::new(),
            bindings: HashMap::new(),
            receivers: HashMap::new(),
            stack: Vec::new(),
        };
        for file in &program.files {
            let top = binder.new_frame(None);
            binder.nav.tops.push(top);
            binder.declare_body(file.file_id, top, &file.script.stmts);
        }
        for file in &program.files {
            binder.link_parents(file);
        }
        for file in &program.files {
            let at = At {
                file: file.file_id,
                frame: binder.nav.tops[file.file_id as usize],
                class: None,
            };
            binder.walk_stmts(at, &file.script.stmts);
        }
        binder.nav
    }

    pub(super) fn file(&self, file_id: u32) -> &'p ProgramFile {
        &self.program.files[file_id as usize]
    }

    pub(super) fn new_frame(&mut self, parent: Option<usize>) -> usize {
        self.nav.frames.push(Frame { parent });
        self.nav.frames.len() - 1
    }

    /// A use of `target` reached through `.` or a keyword argument.
    pub(super) fn occur(&mut self, at: At, span: Span, target: Target) {
        self.record(at.file, span, target, false, false, None);
    }

    pub(super) fn record(
        &mut self,
        file: u32,
        span: Span,
        target: Target,
        definition: bool,
        write: bool,
        frame: Option<usize>,
    ) {
        self.nav.occurrences.push(Occurrence {
            file_id: file,
            span,
            target,
            definition,
            write,
            frame,
        });
    }

    /// Where `res`, as the resolver wrote it for `name` in the innermost frame
    /// of file `file`, lives: a captured cell is followed out to the frame that
    /// owns it, or the global cell of a top-level loop.
    pub(super) fn binding(&self, file: u32, name: &str, res: Res) -> Option<Binding> {
        match res {
            Res::Local(_) | Res::Cell(_) => {
                let mut depth = self.stack.len().checked_sub(1)?;
                let mut res = res;
                loop {
                    let (frame, layout) = self.stack[depth];
                    let captured = match res {
                        Res::Cell(index) => layout.captures.get(index as usize),
                        _ => None,
                    };
                    match captured {
                        Some((_, outer)) if !outer.is_frame() => {
                            return self.binding(file, name, *outer)
                        }
                        Some((_, outer)) => {
                            depth = depth.checked_sub(1)?;
                            res = *outer;
                        }
                        None => return slot(frame, res),
                    }
                }
            }
            Res::Global(slot) | Res::GlobalCell(slot) | Res::Function(slot) => {
                Some(Binding::Global { file, slot })
            }
            Res::Class | Res::Module => Some(Binding::Named {
                file,
                name: name.to_string(),
            }),
            Res::Builtin(_) | Res::Unresolved => None,
        }
    }

    /// The symbol a name use resolved to `res` binds to, if any.
    pub(super) fn symbol(&self, file: u32, name: &str, res: Res) -> Option<usize> {
        self.binding(file, name, res)
            .and_then(|binding| self.bindings.get(&binding).copied())
    }

    /// Bind `name` at `span` in `frame`, held in `binding` (none for a method):
    /// a new symbol, or another definition of the one already there (`such x`
    /// again, or a parameter redeclared).
    pub(super) fn bind(
        &mut self,
        file: u32,
        binding: Option<Binding>,
        frame: Option<usize>,
        name: &str,
        span: Span,
        kind: SymbolKind,
    ) -> usize {
        if let Some(&existing) = binding.as_ref().and_then(|b| self.bindings.get(b)) {
            self.record(file, span, Target::Symbol(existing), true, true, frame);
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
            frame,
            alias: false,
            params: Vec::new(),
            parent: None,
            methods: Vec::new(),
        });
        if let Some(binding) = binding {
            self.bindings.insert(binding, id);
        }
        self.record(file, span, Target::Symbol(id), true, true, frame);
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

    /// What `name` names at the top level of file `file` to other files: a
    /// function, an object, or a constant.
    fn exported(&self, file: u32, name: &str) -> Option<usize> {
        let slot = self.file(file).names.global_slot(name);
        let binding = match slot {
            Some(slot) => Binding::Global { file, slot },
            None => Binding::Named {
                file,
                name: name.to_string(),
            },
        };
        let id = *self.bindings.get(&binding)?;
        matches!(
            self.nav.symbols[id].kind,
            SymbolKind::Function | SymbolKind::Object | SymbolKind::Constant
        )
        .then_some(id)
    }

    /// What `obj.name` names statically: a module's member, a method of the
    /// object a method's `self` is, or a constant of a class (`Point.ORIGIN`,
    /// `shapes.Point.ORIGIN`).
    pub(super) fn member(&self, at: At, obj: &Expr, name: &str) -> Option<Target> {
        let (base, res) = match obj {
            Expr::Ident { name, res, .. } => (name, res),
            Expr::Attr {
                obj: inner,
                name: class,
                ..
            } => match self.member(at, inner, class)? {
                Target::Symbol(class) => return self.class_constant(class, name),
                _ => return None,
            },
            _ => return None,
        };
        let binding = self.binding(at.file, base, *res)?;
        if let Some(&class) = self.receivers.get(&binding) {
            return self.method_of(class, name).map(Target::Symbol);
        }
        let id = *self.bindings.get(&binding)?;
        if self.nav.symbols[id].kind == SymbolKind::Object {
            return self.class_constant(id, name);
        }
        match self.nav.symbols[id].import? {
            ImportOf::Stdlib(module) => {
                let member = module
                    .funcs
                    .iter()
                    .map(|f| f.name)
                    .chain(module.consts.iter().map(|(n, _)| *n))
                    .find(|member| *member == name)?;
                Some(Target::StdlibMember(module, member))
            }
            ImportOf::File(file) => self.exported(file, name).map(Target::Symbol),
        }
    }

    /// The constant `name` of the class `class` (its own or inherited), if `class`
    /// is a class and has one.
    fn class_constant(&self, class: usize, name: &str) -> Option<Target> {
        if self.nav.symbols[class].kind != SymbolKind::Object {
            return None;
        }
        let member = self.method_of(class, name)?;
        let constant = self.nav.symbols[member].kind == SymbolKind::Constant;
        constant.then_some(Target::Symbol(member))
    }

    /// The parameters a keyword argument to `callee` may name: a function's, or
    /// the effective `init`'s of an object.
    pub(super) fn callee_params(&self, at: At, callee: &Expr) -> Vec<usize> {
        let target = match callee {
            Expr::Ident { name, res, .. } => self.symbol(at.file, name, *res).map(Target::Symbol),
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

/// The binding of `frame`'s own slot `res`, if `res` is a slot.
pub(super) fn slot(frame: usize, res: Res) -> Option<Binding> {
    let (cell, index) = match res {
        Res::Cell(index) => (true, index),
        Res::Local(index) => (false, index),
        _ => return None,
    };
    Some(Binding::Slot { frame, cell, index })
}

/// A function's header as written: `such greet much name, mood = "happy"`.
pub(super) fn function_detail(source: &str, def: &FuncDefRef<'_>) -> String {
    let header = params_text(source, def.params);
    if header.is_empty() {
        format!("such {}", def.name)
    } else {
        format!("such {} much {header}", def.name)
    }
}

/// A variable's declaration: `such name`, or `such name = much x: …` when its
/// value is a lambda.
pub(super) fn variable_detail(source: &str, name: &str, value: Option<&Expr>) -> String {
    match value {
        Some(Expr::Lambda { params, .. }) => {
            let header = params_text(source, params);
            let gap = if header.is_empty() { "" } else { " " };
            format!("such {name} = much{gap}{header}: …")
        }
        _ => format!("such {name}"),
    }
}

/// A parameter list as written: `name, mood = "happy", many rest`.
fn params_text(source: &str, params: &crate::ast::Params) -> String {
    let mut header: Vec<String> = params
        .params
        .iter()
        .map(|param| match &param.default {
            Some(default) => format!("{} = {}", param.name, source_text(source, default.span())),
            None => param.name.clone(),
        })
        .collect();
    header.extend(params.vararg.iter().map(|rest| format!("many {rest}")));
    header.join(", ")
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
