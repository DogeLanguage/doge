//! The name-resolution pass. It binds every name use and binding in a file to
//! where it lives at run time ([`Res`]), lays out every function's frame
//! ([`FrameLayout`](crate::ast::FrameLayout)), and applies the declare-before-use rule. The checker,
//! codegen, and the interpreter read what it decided and never resolve a name
//! themselves.
//!
//! Scoping: a function sees its own names, then the names of the functions it is
//! nested in, then the file's top level. A name of the file's top level is,
//! in order, a top-level function, a global variable, an object, a module, or
//! a builtin: any binding shadows a builtin of its name in its whole scope. A
//! loop variable or a caught error's name lives only inside its loop or
//! handler, so only there does it shadow a builtin; every other binding of the
//! top level is a global of the file.

use std::collections::{HashMap, HashSet};

use crate::ast::{class_const_key, hoisted_names, Res, Script, Stmt};
use crate::modules::Program;
use crate::session::{snippet_index, SessionScope};
use crate::symbols::ProgramIndex;
use crate::token::Span;

mod class;
mod frame;
mod lookup;
mod scoped;

#[cfg(test)]
mod tests;
mod walk;

/// One slot of a file's globals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalSlot {
    pub name: String,
    /// Bound to a top-level function, which compiled code reaches statically.
    pub function: bool,
    /// Holds a shared cell ([`crate::ast::Res::GlobalCell`]) rather than a value.
    pub cell: bool,
    /// A top-level loop's variable or a handler's error name: it exists only
    /// inside its loop or handler.
    pub scoped: bool,
}

/// What resolving one file found, besides what it wrote into the tree.
#[derive(Debug, Clone, Default)]
pub struct FileNames {
    /// The file's globals in slot order: every name its top level binds.
    pub globals: Vec<GlobalSlot>,
    /// Each name use the declare-before-use rule rejects, by its span's start.
    pub(crate) unknown: HashMap<u32, Unknown>,
    /// Every binding in the file, in source order.
    pub(crate) declarations: Vec<Declaration>,
    /// Which names each function reads, for the unused-name warnings.
    pub(crate) usage: Usage,
}

impl FileNames {
    /// The global slot the file's top level binds `name` to, if it binds it.
    pub fn global_slot(&self, name: &str) -> Option<u32> {
        self.globals
            .iter()
            .position(|slot| slot.name == name)
            .map(|at| at as u32)
    }
}

/// A name used where the declare-before-use rule does not see it, with what was
/// in scope there, to explain it.
#[derive(Debug, Clone)]
pub(crate) struct Unknown {
    /// The names the use could see, sorted.
    pub(crate) visible: Vec<String>,
    /// Whether the use is inside a method, where `self` is declared.
    pub(crate) sees_self: bool,
    /// The functions around the use, outermost first, by their spans.
    pub(crate) owners: Vec<Span>,
    /// In a constant initializer of a class: the class, and whether the name is
    /// one of its own constants.
    pub(crate) class_const: Option<(String, bool)>,
}

/// One name a file binds: where, the function it belongs to (`None` for the
/// top level), whether it is a variable rather than a definition, and, for a
/// loop variable, a caught error's name, or a comprehension's variable, the
/// block it lives in.
#[derive(Debug, Clone)]
pub(crate) struct Declaration {
    pub(crate) name: String,
    pub(crate) span: Span,
    pub(crate) owner: Option<Span>,
    pub(crate) variable: bool,
    pub(crate) scoped: Option<Block>,
}

/// The block a loop variable, a caught error's name, or a comprehension's
/// variable lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Block {
    Loop,
    Handler,
    Comprehension,
}

/// The names each function's own frame binds that something reads or uses, by
/// the start of the function's span, and the imports any code uses.
#[derive(Debug, Clone, Default)]
pub(crate) struct Usage {
    pub(crate) frames: HashMap<u32, FrameUse>,
    pub(crate) imports: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FrameUse {
    /// Read as a value, or captured by a nested function.
    pub(crate) read: HashSet<String>,
    /// Read or written.
    pub(crate) used: HashSet<String>,
}

/// Resolve every file of a freshly loaded program, each against the program's
/// symbols.
pub(crate) fn resolve_program(program: &mut Program) {
    let index = ProgramIndex::build(program);
    for file in &mut program.files {
        let globals = Globals::default();
        file.names = walk::file(&mut file.script, &index, file.file_id, globals, &[]);
    }
}

/// Resolve a REPL snippet against its session: earlier snippets' names keep
/// their global slots, and the snippet's new globals are numbered after them.
pub fn resolve_snippet(script: &mut Script, session: &SessionScope) -> FileNames {
    let index = snippet_index(script, session);
    resolve_in_session(script, &index, session)
}

/// [`resolve_snippet`] against the snippet's already built `index`.
pub(crate) fn resolve_in_session(
    script: &mut Script,
    index: &ProgramIndex,
    session: &SessionScope,
) -> FileNames {
    let mut globals = Globals::default();
    for name in &session.global_slots {
        globals.add(name, false);
    }
    for func in &session.funcs {
        globals.add(&func.name, true);
    }
    walk::file(script, index, 0, globals, &session.globals)
}

/// A file's globals as they are numbered.
#[derive(Default)]
struct Globals {
    slots: Vec<GlobalSlot>,
    by_name: HashMap<String, u32>,
}

impl Globals {
    /// Number every name `stmts` bind at the top level after the ones already
    /// here, in first-seen order.
    fn declare(&mut self, stmts: &[Stmt]) {
        let cells = frame::celled_globals(stmts);
        let plain = plain_names(stmts);
        let functions: HashSet<&str> = stmts
            .iter()
            .filter_map(|stmt| match stmt {
                Stmt::FuncDef { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        for name in hoisted_names(stmts) {
            let slot = self.add(&name, functions.contains(name.as_str()));
            let global = &mut self.slots[slot as usize];
            global.cell = cells.contains(&name);
            global.scoped = !plain.contains(&name);
        }
        for stmt in stmts {
            if let Stmt::ObjDef { name, consts, .. } = stmt {
                for constant in crate::symbols::const_names(consts) {
                    self.add(&class_const_key(name, constant), false);
                }
            }
        }
    }

    fn add(&mut self, name: &str, function: bool) -> u32 {
        if let Some(&slot) = self.by_name.get(name) {
            let global = &mut self.slots[slot as usize];
            global.function = function;
            global.cell = false;
            global.scoped = false;
            return slot;
        }
        let slot = self.slots.len() as u32;
        self.by_name.insert(name.to_string(), slot);
        self.slots.push(GlobalSlot {
            name: name.to_string(),
            function,
            cell: false,
            scoped: false,
        });
        slot
    }

    fn slot(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }

    /// Whether the top level binds `name` only as a loop variable or a caught
    /// error's name.
    fn block_only(&self, name: &str) -> bool {
        self.slot(name)
            .is_some_and(|slot| self.slots[slot as usize].scoped)
    }

    /// Where the file's globals hold `name`, if they do.
    fn res(&self, name: &str) -> Option<Res> {
        let slot = self.slot(name)?;
        let global = &self.slots[slot as usize];
        Some(if global.function {
            Res::Function(slot)
        } else if global.cell {
            Res::GlobalCell(slot)
        } else {
            Res::Global(slot)
        })
    }
}

/// The names `stmts` bind with anything but a loop variable or a caught
/// error's name, crossing blocks but not function bodies.
pub(crate) fn plain_names(stmts: &[Stmt]) -> HashSet<String> {
    let mut out = HashSet::new();
    collect_plain(stmts, &mut out);
    out
}

fn collect_plain(stmts: &[Stmt], out: &mut HashSet<String>) {
    for stmt in stmts {
        match stmt {
            Stmt::Decl { names, rest, .. } => out.extend(names.iter().chain(rest).cloned()),
            Stmt::ConstDecl { name, .. }
            | Stmt::FuncDef { name, .. }
            | Stmt::ObjDef { name, .. } => {
                out.insert(name.clone());
            }
            Stmt::Import { module, .. } => {
                out.insert(module.clone());
            }
            _ => {}
        }
        crate::ast::for_each_child_block(stmt, &mut |block| collect_plain(block, out));
    }
}
