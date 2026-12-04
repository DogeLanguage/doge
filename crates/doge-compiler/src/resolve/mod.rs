//! The name-resolution pass. It binds every name use and binding in a file to
//! where it lives at run time ([`Res`](crate::ast::Res)), lays out every function's frame
//! ([`FrameLayout`](crate::ast::FrameLayout)), and applies the declare-before-use rule. The checker,
//! codegen, and the interpreter read what it decided and never resolve a name
//! themselves.
//!
//! Scoping: a function sees its own names, then the names of the functions it is
//! nested in, then the file's top level. A name of the file's top level is,
//! in order, a builtin, a top-level function, a global variable, an object, or
//! a module.

use std::collections::{HashMap, HashSet};

use crate::ast::{hoisted_names, Script, Stmt};
use crate::modules::Program;
use crate::session::{snippet_index, SessionScope};
use crate::symbols::ProgramIndex;
use crate::token::Span;

mod frame;
mod lookup;
#[cfg(test)]
mod tests;
mod walk;

/// One slot of a file's globals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalSlot {
    pub name: String,
    /// Bound to a top-level function, which compiled code reaches statically.
    pub function: bool,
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
}

/// One name a file binds: where, the function it belongs to (`None` for the
/// top level), and whether it is a variable rather than a definition.
#[derive(Debug, Clone)]
pub(crate) struct Declaration {
    pub(crate) name: String,
    pub(crate) span: Span,
    pub(crate) owner: Option<Span>,
    pub(crate) variable: bool,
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
        for name in hoisted_names(stmts) {
            let function = stmts
                .iter()
                .any(|stmt| matches!(stmt, Stmt::FuncDef { name: def, .. } if *def == name));
            self.add(&name, function);
        }
    }

    fn add(&mut self, name: &str, function: bool) {
        if let Some(&slot) = self.by_name.get(name) {
            self.slots[slot as usize].function = function;
            return;
        }
        self.by_name
            .insert(name.to_string(), self.slots.len() as u32);
        self.slots.push(GlobalSlot {
            name: name.to_string(),
            function,
        });
    }

    fn slot(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }
}
