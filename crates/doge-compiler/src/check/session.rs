//! A REPL session's accumulated top level, and the [`ProgramIndex`] a snippet is
//! resolved against: the session's definitions with the snippet's own on top.

use super::*;
use crate::symbols::{file_table_of, ClassTable, ProgramIndex};

/// The accumulated top-level scope of a REPL session: every name in scope, the
/// subset that are constants, the functions, objects, and stdlib modules a later
/// snippet can call. A snippet is checked as if these were already declared, so
/// it can reference (and redefine) anything earlier snippets introduced, and its
/// calls are checked for arity and keyword arguments exactly as a build checks
/// them. Built by the interpreter from its live session state, so the checker and
/// the runtime always agree on what exists.
#[derive(Default)]
pub struct SessionScope {
    pub globals: Vec<String>,
    pub consts: Vec<String>,
    pub classes: Vec<ClassInfo>,
    /// Top-level functions still bound to their definition.
    pub funcs: Vec<FuncInfo>,
    /// Imported stdlib modules not shadowed by a variable of the same name.
    pub modules: Vec<String>,
}

/// One class already defined in a REPL session: its name, the parent it inherits
/// from (if any), and the methods it defines itself.
pub struct ClassInfo {
    pub name: String,
    pub parent: Option<String>,
    pub methods: Vec<FuncInfo>,
}

/// One function (or method) already defined in a REPL session, with its header.
pub struct FuncInfo {
    pub name: String,
    pub params: Params,
}

impl SessionScope {
    /// An empty session: no prior declarations. Used by the batch [`check`].
    pub fn empty() -> SessionScope {
        SessionScope::default()
    }
}

/// The index a snippet's calls resolve against: the session's functions, classes,
/// and stdlib modules, minus any name the snippet binds again at its top level,
/// plus the snippet's own definitions and stdlib imports. A non-stdlib import
/// names no module here, since a snippet has no loader.
pub(super) fn snippet_index(script: &Script, session: &SessionScope) -> ProgramIndex {
    let rebound = toplevel_names(script);
    let fresh = |name: &String| !rebound.contains(name.as_str());

    let mut stdlib_imports: HashMap<String, &'static crate::stdlib::Module> = session
        .modules
        .iter()
        .filter(|name| fresh(name))
        .filter_map(|name| Some((name.clone(), crate::stdlib::module(name)?)))
        .collect();
    for stmt in &script.stmts {
        if let Stmt::Import {
            module, path: None, ..
        } = stmt
        {
            if let Some(found) = crate::stdlib::module(module) {
                stdlib_imports.insert(module.clone(), found);
            }
        }
    }

    let mut table = file_table_of(&script.stmts, stdlib_imports, HashMap::new());
    for func in session.funcs.iter().filter(|f| fresh(&f.name)) {
        table.funcs.insert(func.name.clone(), func.params.clone());
    }
    table
        .consts
        .extend(session.consts.iter().filter(|c| fresh(c)).cloned());

    let mut classes = ClassTable::default();
    for class in session.classes.iter().filter(|c| fresh(&c.name)) {
        let methods = class
            .methods
            .iter()
            .map(|m| (m.name.clone(), m.params.clone()))
            .collect();
        classes.add(0, class.name.clone(), class.parent.clone(), methods);
    }
    classes.add_script(0, &script.stmts);

    ProgramIndex {
        files: vec![table],
        classes: classes.link(),
    }
}

/// Every name a script binds at its top level: variables, constants, loop and
/// error names, functions, objects, and imports.
fn toplevel_names(script: &Script) -> HashSet<String> {
    let mut names: HashSet<String> = crate::ast::hoisted_names(&script.stmts)
        .into_iter()
        .collect();
    for stmt in &script.stmts {
        match stmt {
            Stmt::ObjDef { name, .. } => {
                names.insert(name.clone());
            }
            Stmt::Import { module, .. } => {
                names.insert(module.clone());
            }
            _ => {}
        }
    }
    names
}
