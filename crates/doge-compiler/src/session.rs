//! A REPL session's accumulated top level, and the [`ProgramIndex`] a snippet is
//! resolved and checked against: the session's definitions with the snippet's
//! own on top.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::ast::{imported_name, Params, Parent, Script, Stmt};
use crate::symbols::{file_table_of, ClassTable, FileTable, ProgramIndex};

/// The accumulated top-level scope of a REPL session. A snippet is checked as if
/// these were already declared, so it can reference (and redefine) anything
/// earlier snippets introduced, and its calls are checked exactly as a build
/// checks them. The interpreter builds it from its live session state, so the
/// checker and the runtime agree on what exists.
#[derive(Default)]
pub struct SessionScope {
    /// The names in scope at the top level.
    pub globals: Vec<String>,
    /// Every name the session's top level ever gave a global slot, in slot order:
    /// a snippet's new globals are numbered after them.
    pub global_slots: Vec<String>,
    pub consts: Vec<String>,
    pub classes: Vec<ClassInfo>,
    /// Top-level functions still bound to their definition.
    pub funcs: Vec<FuncInfo>,
    /// Imported stdlib modules not shadowed by a variable of the same name: each
    /// bound name (an alias, or the module's own name) and its module.
    pub modules: Vec<(String, &'static crate::stdlib::Module)>,
    /// Imported user modules not shadowed by a variable of the same name. A later
    /// entry with the same name wins, so a snippet's own imports go last.
    pub user_modules: Vec<ModuleInfo>,
}

/// A user module a REPL session imported, by its local name, with its top-level
/// statements: its functions, objects, and constants are checked like a build's.
pub struct ModuleInfo {
    pub name: String,
    pub stmts: Arc<[Stmt]>,
}

/// One class already defined in a REPL session; `methods` and `consts` hold only
/// the ones it defines itself.
pub struct ClassInfo {
    pub name: String,
    pub parent: Option<Parent>,
    pub methods: Vec<FuncInfo>,
    pub consts: Vec<String>,
}

/// One function (or method) already defined in a REPL session, with its header.
pub struct FuncInfo {
    pub name: String,
    pub params: Params,
}

impl SessionScope {
    /// No prior declarations: what the batch [`crate::check()`] uses.
    pub fn empty() -> SessionScope {
        SessionScope::default()
    }
}

/// The index a snippet's calls resolve against: the session's functions, classes,
/// and modules, minus any name the snippet binds again at its top level, plus the
/// snippet's own definitions and imports. The snippet is file 0; each user module
/// is a file after it.
pub(crate) fn snippet_index(script: &Script, session: &SessionScope) -> ProgramIndex {
    let rebound = toplevel_names(script);
    let fresh = |name: &String| !rebound.contains(name.as_str());

    let mut stdlib_imports: HashMap<String, &'static crate::stdlib::Module> = session
        .modules
        .iter()
        .filter(|(name, _)| fresh(name))
        .cloned()
        .collect();
    for stmt in &script.stmts {
        if let Stmt::Import {
            module,
            path: None,
            alias,
            ..
        } = stmt
        {
            if let Some(found) = crate::stdlib::module(imported_name(module, alias.as_ref())) {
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
        let named = (class.name.clone(), crate::token::Span::default());
        classes.add(
            0,
            named,
            class.parent.clone(),
            (methods, class.consts.clone()),
        );
    }
    classes.add_script(0, &script.stmts);

    let mut files: Vec<FileTable> = Vec::new();
    let bound = bound_names(script);
    for module in &session.user_modules {
        if bound.contains(module.name.as_str()) {
            continue;
        }
        let file_id = files.len() as u32 + 1;
        files.push(file_table_of(&module.stmts, HashMap::new(), HashMap::new()));
        classes.add_script(file_id, &module.stmts);
        table.user_imports.insert(module.name.clone(), file_id);
    }
    files.insert(0, table);

    ProgramIndex {
        classes: classes.link(&files),
        files,
    }
}

/// Every name a script binds at its top level, except through an import.
fn bound_names(script: &Script) -> HashSet<String> {
    let mut names: HashSet<String> = crate::ast::hoisted_names(&script.stmts)
        .into_iter()
        .collect();
    for stmt in &script.stmts {
        if let Stmt::ObjDef { name, .. } = stmt {
            names.insert(name.clone());
        }
    }
    names
}

/// Every name a script binds at its top level: variables, constants, loop and
/// error names, functions, objects, and imports.
fn toplevel_names(script: &Script) -> HashSet<String> {
    let mut names = bound_names(script);
    for stmt in &script.stmts {
        if let Stmt::Import { module, .. } = stmt {
            names.insert(module.clone());
        }
    }
    names
}
