//! A `doge repl` session: snippets run in one shared top level (file 0), each a
//! file of its own so an error shows its own source line, and the user modules
//! they import load once per session.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use doge_compiler as dc;
use doge_runtime::{DogeResult, Value};

use crate::{
    by_id, func_info, resolved_imports, ClassInfo, Ctx, Interp, Locals, ModuleRef, SessionScope,
    Slot, Unit,
};

/// The session's shared top level, and the main script's file outside a session.
pub(crate) const SESSION: u32 = 0;

/// Joins a class constant's name to its class's id in the session's slot names;
/// no name a program writes holds it.
const CLASS_ID_MARK: char = '#';

/// A REPL snippet ready to run: parsed, checked against
/// [`Interp::session_scope`], with the modules it imports loaded by
/// [`dc::load_snippet_modules`].
pub struct Snippet {
    pub path: String,
    pub source: String,
    pub script: dc::Script,
    pub modules: dc::Program,
}

impl Interp {
    /// Evaluate one snippet in the session: import its modules (a module the
    /// session already imported is reused), integrate its definitions, run its
    /// statements, and return the value of a trailing bare expression for the
    /// prompt to echo (`None` when the last statement is not a bare expression).
    ///
    /// A module that fails to initialize leaves the session as it was. A
    /// statement that fails keeps what ran before it, as any REPL does, but a name
    /// the snippet would have introduced later is not left behind as `none`.
    pub fn eval_snippet(&mut self, snippet: Snippet) -> DogeResult<Option<Value>> {
        self.eval_with_modules(snippet, true)
    }

    /// Import every module of `snippet` afresh from disk, re-running its
    /// initializers, and rebind the names it imports: `:reload`. Values made from
    /// the old modules keep their old code, as after a reload anywhere.
    pub fn reload(&mut self, snippet: Snippet) -> DogeResult<()> {
        self.eval_with_modules(snippet, false).map(|_| ())
    }

    /// The session's user-module imports: each live name and its module's file.
    pub fn user_imports(&self) -> Vec<(String, PathBuf)> {
        let entry = self.scope_of(SESSION);
        let mut imports: Vec<(String, PathBuf)> = entry
            .imports
            .iter()
            .filter(|(name, _)| !entry.globals.is_bound(name))
            .filter_map(|(name, module)| match module {
                ModuleRef::User(fid) => self
                    .module_paths
                    .get(fid)
                    .map(|path| (name.clone(), PathBuf::from(path))),
                ModuleRef::Stdlib(_) => None,
            })
            .collect();
        imports.sort();
        imports
    }

    fn eval_with_modules(&mut self, snippet: Snippet, reuse: bool) -> DogeResult<Option<Value>> {
        let Snippet {
            path,
            source,
            mut script,
            modules,
        } = snippet;
        let fid = self.next_fid();
        self.reserve_file(fid, &path, SESSION);
        self.set_source(fid, &path, &source);
        let top = Locals::default();
        let cx = Ctx::top(&top, fid);
        let imported = self.import_modules(&modules, reuse);
        let module_fids = match script.stmts.iter().find_map(|stmt| match stmt {
            dc::Stmt::Import { span, .. } => Some(*span),
            _ => None,
        }) {
            Some(span) => self.at(imported, cx, span)?,
            None => imported?,
        };
        let imports = resolved_imports(by_id(&modules.files, 0), |local| {
            *by_id(&module_fids, local as usize)
        });
        let names = dc::resolve_snippet(&mut script, &self.snippet_scope(&modules));

        let stmts: Arc<[dc::Stmt]> = Arc::from(script.stmts);
        let before: HashSet<usize> = (self.globals(SESSION).values.iter().enumerate())
            .filter(|(_, slot)| slot.get().is_some())
            .map(|(at, _)| at)
            .collect();
        let classes_before = self.scope_of(SESSION).class_ids.clone();
        self.integrate(Unit {
            fid,
            home: SESSION,
            path: Arc::from(path.as_str()),
            stmts: stmts.clone(),
            globals: names.globals.clone(),
            imports,
        });
        let last = stmts.len().checked_sub(1);
        let mut echo = None;
        for (i, stmt) in stmts.iter().enumerate() {
            let ran = match stmt {
                dc::Stmt::FuncDef { .. } | dc::Stmt::Import { .. } => Ok(None),
                dc::Stmt::ObjDef { .. } => self.exec_class_consts(stmt, cx).map(|()| None),
                dc::Stmt::ExprStmt { expr } if Some(i) == last => self.eval(expr, cx).map(Some),
                _ => self.exec_stmt(stmt, cx).map(|_| None),
            };
            match ran {
                Ok(value) => echo = value,
                Err(err) => {
                    self.forget_unreached(&stmts, i, &before, &classes_before);
                    self.track_consts(&stmts, Some(i));
                    return Err(err);
                }
            }
        }
        self.track_consts(&stmts, None);
        Ok(echo)
    }

    /// Integrates the modules `program` loaded and returns each program file id's
    /// session file id. With `reuse`, a module the session already imported keeps
    /// its file id and is not run again. A failed initializer registers nothing.
    fn import_modules(&mut self, program: &dc::Program, reuse: bool) -> DogeResult<Vec<u32>> {
        let mut fids = Vec::with_capacity(program.files.len());
        let mut fresh = Vec::new();
        for file in &program.files {
            if file.is_entry {
                fids.push(SESSION);
                continue;
            }
            let key = module_key(&file.path);
            let fid = match self.module_ids.get(&key) {
                Some(&fid) if reuse => fid,
                _ => {
                    let fid = self.next_fid();
                    self.reserve_file(fid, &file.shown_path, fid);
                    fresh.push((file, key));
                    fid
                }
            };
            fids.push(fid);
        }
        let in_order = program
            .init_order
            .iter()
            .filter_map(|&local| fresh.iter().find(|(file, _)| file.file_id == local));
        for (file, _) in in_order {
            let fid = *by_id(&fids, file.file_id as usize);
            let imports = resolved_imports(file, |local| *by_id(&fids, local as usize));
            self.integrate(Unit {
                fid,
                home: fid,
                path: Arc::from(file.shown_path.as_str()),
                stmts: Arc::from(file.script.stmts.as_slice()),
                globals: file.names.globals.clone(),
                imports,
            });
            self.set_source(fid, &file.shown_path, &file.source);
        }
        for &local in &program.init_order {
            if fresh.iter().any(|(file, _)| file.file_id == local) {
                let stmts = by_id(&program.files, local as usize).script.stmts.clone();
                self.init_module(&stmts, *by_id(&fids, local as usize))?;
            }
        }
        for (file, key) in fresh {
            let fid = *by_id(&fids, file.file_id as usize);
            self.module_ids.insert(key, fid);
            self.module_paths.insert(fid, file.path.clone());
        }
        Ok(fids)
    }

    /// After statement `failed` raised: drops each name the snippet introduced that
    /// no finished statement bound, and each class whose constants did not all
    /// run, so its name means what it meant before. A function the snippet
    /// defines stays, and so does a class without constants: a snippet's
    /// functions and classes exist from its start, as a script's do.
    fn forget_unreached(
        &mut self,
        stmts: &[dc::Stmt],
        failed: usize,
        before: &HashSet<usize>,
        classes_before: &HashMap<String, u32>,
    ) {
        let mut kept: HashSet<String> = HashSet::new();
        for (i, stmt) in stmts.iter().enumerate() {
            if survives(stmt, i, Some(failed)) {
                kept.extend(dc::hoisted_names(std::slice::from_ref(stmt)));
            } else if let dc::Stmt::ObjDef { name, .. } = stmt {
                let class_ids = &mut self.scope_of_mut(SESSION).class_ids;
                match classes_before.get(name) {
                    Some(&old) => class_ids.insert(name.clone(), old),
                    None => class_ids.remove(name),
                };
            }
        }
        let globals = &mut self.scope_of_mut(SESSION).globals;
        let slots = globals.names.iter().zip(&mut globals.values).enumerate();
        for (at, (name, value)) in slots {
            if !before.contains(&at) && !kept.contains(name) {
                *value = Slot::Unset;
            }
        }
    }

    /// The session's constants after the snippet `stmts` ran, up to the
    /// statement that `failed`: a name a `so` anywhere at its top level declares
    /// is one, and a name it binds any other way is not.
    fn track_consts(&mut self, stmts: &[dc::Stmt], failed: Option<usize>) {
        let mut consts = Vec::new();
        let mut plain = Vec::new();
        for (i, stmt) in stmts.iter().enumerate() {
            if survives(stmt, i, failed) {
                bindings(stmt, &mut consts, &mut plain);
            }
        }
        self.session_consts.retain(|name| !plain.contains(name));
        for name in consts {
            if !self.session_consts.contains(&name) {
                self.session_consts.push(name);
            }
        }
    }

    /// The session's accumulated top-level scope, for seeding the checker of the
    /// next snippet. Built from live interpreter state so the checker and runtime
    /// never disagree about what is in scope: a function counts only while its
    /// name still holds it, and a class or import only while no variable of the
    /// same name shadows it. A class lists every method it answers, inherited ones
    /// included, and no parent: its ancestry was fixed when it was defined, even if
    /// a parent's name now means something else.
    pub fn session_scope(&self) -> SessionScope {
        let entry = self.scope_of(SESSION);
        let cells = &entry.globals;
        let mut globals: Vec<String> = cells.bound().map(|(name, _)| name.clone()).collect();
        globals.extend(entry.imports.keys().cloned());
        globals.extend(entry.class_ids.keys().cloned());
        let funcs = entry
            .funcs
            .iter()
            .filter(|(name, id)| {
                cells.get(name).is_some_and(
                    |value| matches!(value, Value::Function(f) if f.fn_id as usize == **id),
                )
            })
            .map(|(name, id)| self.func_info(name, *id))
            .collect();
        let classes = entry
            .class_ids
            .iter()
            .filter(|(name, _)| !cells.is_bound(name))
            .map(|(name, id)| self.class_info(name, *id))
            .collect();
        let mut modules = Vec::new();
        let mut user_modules = Vec::new();
        for (name, module) in &entry.imports {
            if cells.is_bound(name) {
                continue;
            }
            match module {
                ModuleRef::Stdlib(module) => modules.push((name.clone(), *module)),
                ModuleRef::User(fid) => user_modules.push(dc::ModuleInfo {
                    name: name.clone(),
                    stmts: self.module_stmts(*fid),
                }),
            }
        }
        SessionScope {
            globals,
            global_slots: self.session_slot_names(),
            consts: self.session_consts.clone(),
            classes,
            funcs,
            modules,
            user_modules,
        }
    }

    /// [`session_scope`](Self::session_scope) with the user modules a snippet
    /// imports added, as the session will see them: a module it already imported
    /// keeps the version it loaded then.
    pub fn snippet_scope(&self, modules: &dc::Program) -> SessionScope {
        let mut scope = self.session_scope();
        for (name, local) in &by_id(&modules.files, 0).user_imports {
            let file = by_id(&modules.files, *local as usize);
            let stmts = match self.module_ids.get(&module_key(&file.path)) {
                Some(fid) => self.module_stmts(*fid),
                None => Arc::from(file.script.stmts.as_slice()),
            };
            scope.user_modules.push(dc::ModuleInfo {
                name: name.clone(),
                stmts,
            });
        }
        scope
    }

    /// The names of the session's global slots, in slot order, with each class
    /// constant's named after its class's id: a later class of the same name
    /// then gets slots of its own, and the earlier one keeps its values.
    fn session_slot_names(&self) -> Vec<String> {
        let mut names = self.globals(SESSION).names.clone();
        for (class_id, class) in self.classes.iter().enumerate() {
            if class.consts.is_empty() || self.home(class.fid) != SESSION {
                continue;
            }
            for (constant, slot) in &class.consts {
                if let Some(name) = names.get_mut(*slot as usize) {
                    *name = format!(
                        "{}{CLASS_ID_MARK}{class_id}",
                        dc::class_const_key(&class.name, constant)
                    );
                }
            }
        }
        names
    }

    /// A class an earlier snippet defined, its methods flattened down its
    /// ancestry; a built-in error class it inherits stays its parent.
    fn class_info(&self, name: &str, class_id: u32) -> ClassInfo {
        let mut methods: Vec<dc::FuncInfo> = Vec::new();
        let mut consts: Vec<String> = Vec::new();
        for cid in self.ancestry(class_id) {
            let class = self.class(cid);
            for (method, template) in &class.methods {
                if !methods.iter().any(|seen| seen.name == *method) {
                    methods.push(func_info(method, template));
                }
            }
            for (name, _) in &class.consts {
                if !consts.contains(name) {
                    consts.push(name.clone());
                }
            }
        }
        let builtin = self
            .ancestry(class_id)
            .find_map(|cid| dc::BUILTIN_CLASSES.get(cid as usize));
        ClassInfo {
            name: name.to_string(),
            parent: builtin.map(|class| dc::Parent::named(class)),
            methods,
            consts,
        }
    }

    #[expect(
        clippy::expect_used,
        reason = "a module gets its file id only as it is integrated as a unit"
    )]
    fn module_stmts(&self, fid: u32) -> Arc<[dc::Stmt]> {
        self.units
            .iter()
            .find(|unit| unit.fid == fid)
            .map(|unit| unit.stmts.clone())
            .expect("compiler bug: every imported module was integrated as a unit")
    }

    #[expect(
        clippy::unreachable,
        reason = "a file's top-level function names map only to the user functions analysis made"
    )]
    fn func_info(&self, name: &str, fn_id: usize) -> dc::FuncInfo {
        let crate::Callable::User(template) = self.callable(fn_id).as_ref() else {
            unreachable!("compiler bug: a top-level function id points at a native");
        };
        func_info(name, template)
    }
}

/// A module's identity: two routes to one file import it once.
fn module_key(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path))
}

/// Whether what statement `at` of a snippet binds is kept when statement
/// `failed` raised (`None`: nothing did). Functions, and classes with no
/// constants to run, exist from the snippet's start.
fn survives(stmt: &dc::Stmt, at: usize, failed: Option<usize>) -> bool {
    let Some(failed) = failed else {
        return true;
    };
    match stmt {
        dc::Stmt::FuncDef { .. } => true,
        dc::Stmt::ObjDef { consts, .. } => at < failed || consts.is_empty(),
        dc::Stmt::Decl { .. } | dc::Stmt::ConstDecl { .. } => at < failed,
        _ => at <= failed,
    }
}

/// The names `stmt` declares with `so` into `consts` and binds any other way
/// into `plain`, crossing blocks but not function bodies.
fn bindings(stmt: &dc::Stmt, consts: &mut Vec<String>, plain: &mut Vec<String>) {
    match stmt {
        dc::Stmt::ConstDecl { name, .. } => consts.push(name.clone()),
        dc::Stmt::Decl { names, rest, .. } => plain.extend(names.iter().chain(rest).cloned()),
        dc::Stmt::FuncDef { name, .. } | dc::Stmt::ObjDef { name, .. } => plain.push(name.clone()),
        dc::Stmt::Import { module, .. } => plain.push(module.clone()),
        _ => {}
    }
    dc::for_each_child_block(stmt, &mut |block| {
        for stmt in block {
            bindings(stmt, consts, plain);
        }
    });
}

/// The global slot `slot` as a message names it: a class constant without the
/// class id the session's slot name carries.
pub(crate) fn shown_name(slot: &str) -> &str {
    slot.split_once(CLASS_ID_MARK)
        .map_or(slot, |(name, _)| name)
}
