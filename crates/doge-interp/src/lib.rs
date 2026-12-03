//! Doge's tree-walking interpreter: evaluates a checked AST through
//! `doge-runtime`, so it behaves exactly like the compiled program without a
//! rustc build. The examples parity suite enforces that.
//!
//! This crate is an internal component of the `doge` CLI
//! ([`dogelang`](https://crates.io/crates/dogelang)), published only so `cargo install dogelang`
//! can build it. It has no stable API: anything may change in any release.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use doge_compiler as dc;
use doge_runtime::{DogeError, DogeResult, ErrorKind, Value};

mod analyze;
mod call;
mod exec;
mod expr;
mod natives;
mod pack;
mod session;
#[cfg(test)]
mod tests;

pub use dc::{ClassInfo, FuncInfo, ReplParse, SessionScope};
pub use session::Snippet;

/// The compiled runtime's own binding cell, so closures capture by sharing
/// exactly as in compiled code.
type Cell = doge_runtime::Cell;

/// A function call gets a fresh scope seeded with its captures and parameters; a
/// file's top level keeps one persistent scope (the REPL session's globals).
type Scope = Rc<RefCell<HashMap<String, Cell>>>;

fn scope() -> Scope {
    Rc::new(RefCell::new(HashMap::new()))
}

fn cell(value: Value) -> Cell {
    Rc::new(RefCell::new(value))
}

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Asks every interpreter in the process to stop at its next loop iteration or
/// call: Ctrl-C in the REPL. The stop cannot be caught by `pls`/`oh no`.
pub fn interrupt() {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

/// Whether an interrupt arrived since the last call, clearing it.
pub fn take_interrupt() -> bool {
    INTERRUPTED.swap(false, Ordering::Relaxed)
}

fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Relaxed)
}

/// Unwinds the running code once an interrupt is pending. The session that asked
/// for it reports the stop itself, so this error is never shown.
fn check_interrupt() -> DogeResult<()> {
    if interrupted() {
        return Err(DogeError::new(ErrorKind::ValueError, "interrupted"));
    }
    Ok(())
}

/// A resolved `so` import; `User` holds the module's file id.
#[derive(Clone, Copy)]
enum ModuleRef {
    Stdlib(&'static dc::Module),
    User(u32),
}

/// One source file or REPL snippet. Its definitions and globals live in the
/// scope of its `home`: the file itself, or for a snippet the session's file 0.
struct FileMeta {
    path: Rc<str>,
    source: Rc<str>,
    home: u32,
}

/// A home file's top level. Only a home's entry in `Interp::scopes` is used.
#[derive(Default)]
struct FileScope {
    globals: Scope,
    imports: HashMap<String, ModuleRef>,
    /// The `fn_id` of each function defined inside a top-level block.
    block_funcs: HashMap<String, usize>,
    /// Top-level function name to `fn_id`.
    funcs: HashMap<String, usize>,
    /// Class name to `class_id`.
    class_ids: HashMap<String, u32>,
}

/// What integrating one file or snippet did. A pup replays its session's units
/// in order, so it rebuilds the very same function and class ids.
struct Unit {
    fid: u32,
    home: u32,
    path: Arc<str>,
    stmts: Arc<[dc::Stmt]>,
    imports: Vec<(String, ModuleRef)>,
}

/// `func` is the user function whose body is running, `None` at a file's top level.
#[derive(Clone, Copy)]
struct Ctx<'a> {
    frame: &'a Scope,
    fid: u32,
    func: Option<&'a Template>,
}

impl<'a> Ctx<'a> {
    fn top(frame: &'a Scope, fid: u32) -> Ctx<'a> {
        Ctx {
            frame,
            fid,
            func: None,
        }
    }
}

/// A user-defined function, method, or closure.
struct Template {
    file_id: u32,
    params: dc::Params,
    body: Rc<[dc::Stmt]>,
    /// Names the captured cells a closure value carries, in the same order, so a
    /// call can rebuild the captured scope.
    capture_names: Vec<String>,
    /// Each function the body defines, to its `fn_id`.
    nested: HashMap<String, usize>,
    /// For a method, its class's parent, which `super` resolves against.
    super_class: Option<u32>,
}

/// A builtin or stdlib module function, as the compiler table wires it.
struct Native {
    name: String,
    arity: (usize, usize),
    target: NativeTarget,
}

enum NativeTarget {
    Runtime(doge_runtime::NativeFn),
    /// The one native that needs interpreter state.
    PackZoom,
}

enum Callable {
    User(Template),
    Native(Native),
    /// A class name used as a value; holds its `class_id`.
    Ctor(u32),
}

/// One class, keyed by a program-wide `class_id`. Methods live only here, so no
/// function value can run one without its receiver.
struct ClassData {
    name: String,
    file_id: u32,
    parent: Option<u32>,
    methods: HashMap<String, Rc<Template>>,
    ctor_fn_id: usize,
}

enum Flow {
    Normal,
    Return(Value),
    Break,
    Continue,
}

/// An interpreter session. A `doge repl` session reuses one `Interp` across
/// snippets, so bindings persist.
pub struct Interp {
    callables: Vec<Rc<Callable>>,
    classes: Vec<Rc<ClassData>>,
    /// Indexed by file id.
    files: Vec<FileMeta>,
    /// Indexed by file id, like `files`.
    scopes: Vec<FileScope>,
    /// Stable for the session, so builtin function values keep working.
    builtin_ids: HashMap<String, usize>,
    module_fn_ids: HashMap<(String, String), usize>,
    depth: usize,
    cur_fid: u32,
    cur_line: u32,
    /// A module constant initializer that failed during integration. It surfaces
    /// when the entry runs, matching the compiled program's initialization order.
    pending_module_error: Option<DogeError>,
    /// Names declared with `so … =` in the entry scope, so the REPL's checker keeps
    /// rejecting reassignment to them across snippets.
    session_consts: Vec<String>,
    /// Every unit integrated so far, in order, shared with `pack.zoom` pups.
    units: Vec<Arc<Unit>>,
    /// Each user module the session imported, by canonical path, to its file id.
    module_ids: HashMap<PathBuf, u32>,
}

impl Default for Interp {
    fn default() -> Self {
        Interp::new()
    }
}

impl Interp {
    /// Integrate a loaded program and run its entry file to completion.
    pub fn run(&mut self, program: Arc<dc::Program>) -> DogeResult<()> {
        self.integrate_program(&program);
        self.run_entry(&program)
    }

    /// Integrate a loaded program *without* running its entry body: the setup the
    /// test runner needs before it drives individual `test`-prefixed functions with
    /// [`call_entry_function`](Self::call_entry_function). A module constant
    /// initializer that failed during integration surfaces here.
    pub fn prepare(&mut self, program: Arc<dc::Program>) -> DogeResult<()> {
        self.integrate_program(&program);
        if let Some(err) = self.pending_module_error.take() {
            return Err(err);
        }
        // The entry file's own constants aren't in `init_order`, and tests read them.
        let entry_consts = program.files[0].script.stmts.clone();
        self.init_module(&entry_consts, 0)
    }

    /// The file id and line the interpreter last executed: the site of an uncaught
    /// error.
    pub fn error_site(&self) -> (usize, u32) {
        (self.cur_fid as usize, self.cur_line)
    }

    /// The path and source text of file `fid`, such as the one
    /// [`error_site`](Self::error_site) names. A REPL snippet is a file of its own.
    pub fn file_source(&self, fid: usize) -> Option<(&str, &str)> {
        self.files.get(fid).map(|file| (&*file.path, &*file.source))
    }

    /// A fresh session with only the runtime natives (builtins + stdlib) registered.
    pub fn new() -> Interp {
        let mut interp = Interp {
            callables: Vec::new(),
            classes: Vec::new(),
            files: Vec::new(),
            scopes: Vec::new(),
            builtin_ids: HashMap::new(),
            module_fn_ids: HashMap::new(),
            depth: 0,
            cur_fid: 0,
            cur_line: 0,
            pending_module_error: None,
            session_consts: Vec::new(),
            units: Vec::new(),
            module_ids: HashMap::new(),
        };
        interp.reserve_file(0, "<repl>", 0);
        interp.register_natives();
        interp
    }

    /// Makes room for file `fid` and names it; its scope starts empty.
    fn reserve_file(&mut self, fid: u32, path: &str, home: u32) {
        let fid = fid as usize;
        while self.files.len() <= fid {
            self.files.push(FileMeta {
                path: Rc::from(""),
                source: Rc::from(""),
                home: self.files.len() as u32,
            });
            self.scopes.push(FileScope::default());
        }
        self.files[fid].path = Rc::from(path);
        self.files[fid].home = home;
    }

    fn next_fid(&self) -> u32 {
        self.files.len() as u32
    }

    /// The scope file `fid`'s top-level names live in.
    fn scope_of(&self, fid: u32) -> &FileScope {
        &self.scopes[self.files[fid as usize].home as usize]
    }

    fn scope_of_mut(&mut self, fid: u32) -> &mut FileScope {
        let home = self.files[fid as usize].home as usize;
        &mut self.scopes[home]
    }

    fn globals(&self, fid: u32) -> Scope {
        self.scope_of(fid).globals.clone()
    }

    fn import_ref(&self, fid: u32, name: &str) -> Option<ModuleRef> {
        self.scope_of(fid).imports.get(name).copied()
    }

    fn lookup(&self, cx: Ctx, name: &str) -> Option<Cell> {
        if let Some(c) = cx.frame.borrow().get(name) {
            return Some(c.clone());
        }
        self.global(cx.fid, name)
    }

    fn global(&self, fid: u32, name: &str) -> Option<Cell> {
        self.scope_of(fid).globals.borrow().get(name).cloned()
    }

    fn class_id_in(&self, fid: u32, name: &str) -> Option<u32> {
        self.scope_of(fid).class_ids.get(name).copied()
    }

    /// Mirrors the compiled program's `cur_file`/`cur_line`, so an error reports
    /// the line it was raised at.
    fn mark(&mut self, fid: u32, span: dc::Span) {
        self.cur_fid = fid;
        self.cur_line = span.line;
    }

    fn cur_path(&self) -> Rc<str> {
        self.files
            .get(self.cur_fid as usize)
            .map(|file| file.path.clone())
            .unwrap_or_else(|| Rc::from("<repl>"))
    }

    fn integrate_program(&mut self, program: &dc::Program) {
        for file in &program.files {
            self.reserve_file(file.file_id, &file.path, file.file_id);
        }
        for file in &program.files {
            let imports = resolved_imports(file, |target| target);
            self.integrate(Unit {
                fid: file.file_id,
                home: file.file_id,
                path: Arc::from(file.path.as_str()),
                stmts: Arc::from(file.script.stmts.as_slice()),
                imports,
            });
            self.files[file.file_id as usize].source = Rc::from(file.source.as_str());
        }
        // Dependency order, so a module that reads another's constant finds it ready.
        for &fid in &program.init_order {
            let stmts = program.files[fid as usize].script.stmts.clone();
            if let Err(err) = self.init_module(&stmts, fid) {
                self.pending_module_error = Some(err);
                break;
            }
        }
    }

    /// Integrate one unit and remember it for any pup started later.
    fn integrate(&mut self, unit: Unit) {
        let unit = Arc::new(unit);
        self.replay(&unit);
        self.units.push(unit);
    }

    /// Registers a unit's imports and definitions and pre-binds its names; runs
    /// nothing.
    fn replay(&mut self, unit: &Unit) {
        self.reserve_file(unit.fid, &unit.path, unit.home);
        for (name, module) in &unit.imports {
            self.scope_of_mut(unit.fid)
                .imports
                .insert(name.clone(), *module);
        }
        self.analyze_file(&unit.stmts, unit.fid);
        self.hoist_file(&unit.stmts, unit.fid);
    }

    /// Pre-binds hoisted names to `none`, mirroring the compiler's `Env` fields.
    fn hoist_file(&mut self, stmts: &[dc::Stmt], fid: u32) {
        let globals = self.globals(fid);
        for name in dc::hoisted_names(stmts) {
            globals
                .borrow_mut()
                .entry(name)
                .or_insert_with(|| cell(Value::None));
        }
        self.hoist_functions(stmts, Ctx::top(&globals, fid));
    }

    /// Run one file's constant initializers in its own scope (a module during
    /// integration, or the entry file when [`prepare`](Self::prepare) sets up tests).
    fn init_module(&mut self, stmts: &[dc::Stmt], fid: u32) -> DogeResult<()> {
        let globals = self.globals(fid);
        for stmt in stmts {
            if matches!(stmt, dc::Stmt::ConstDecl { .. }) {
                self.exec_stmt(stmt, Ctx::top(&globals, fid))?;
            }
        }
        Ok(())
    }

    fn run_entry(&mut self, program: &dc::Program) -> DogeResult<()> {
        if let Some(err) = self.pending_module_error.take() {
            return Err(err);
        }
        let entry = &program.files[0];
        let globals = self.globals(0);
        for stmt in &entry.script.stmts {
            if matches!(
                stmt,
                dc::Stmt::FuncDef { .. } | dc::Stmt::ObjDef { .. } | dc::Stmt::Import { .. }
            ) {
                continue;
            }
            match self.exec_stmt(stmt, Ctx::top(&globals, 0))? {
                Flow::Normal => {}
                // The checker rejects top-level `return`/`bork`/`continue`.
                _ => break,
            }
        }
        Ok(())
    }
}

/// A file's `so` imports, with each user module's id mapped through `fid_of`.
fn resolved_imports(
    file: &dc::ProgramFile,
    fid_of: impl Fn(u32) -> u32,
) -> Vec<(String, ModuleRef)> {
    let stdlib = file
        .stdlib_imports
        .iter()
        .map(|(name, module)| (name.clone(), ModuleRef::Stdlib(module)));
    let user = file
        .user_imports
        .iter()
        .map(|(name, target)| (name.clone(), ModuleRef::User(fid_of(*target))));
    stdlib.chain(user).collect()
}

fn func_info(name: &str, template: &Template) -> FuncInfo {
    FuncInfo {
        name: name.to_string(),
        params: template.params.clone(),
    }
}
