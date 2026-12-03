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
use doge_runtime::{DogeError, DogeResult, ErrorKind, Frame, SourceTable, Value};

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

/// The path of a REPL session's snippets until a session names them.
const REPL_PATH: &str = "<repl>";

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
    /// The name a stack frame shows: `Shibe.speak` for a method.
    label: Rc<str>,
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
    /// Indexed by file id: the file whose scope holds that file's definitions and
    /// globals, the file itself or, for a REPL snippet, the session's file 0.
    home_of: Vec<u32>,
    /// Indexed by file id, like `files`.
    scopes: Vec<FileScope>,
    /// Stable for the session, so builtin function values keep working.
    builtin_ids: HashMap<String, usize>,
    module_fn_ids: HashMap<(String, String), usize>,
    /// Each file's path and lines, for `err.file` and uncaught reports.
    sources: SourceTable,
    depth: usize,
    /// Set while a parameter default is evaluated: its failure is located at the
    /// call that needed it, as in the compiled program.
    unsited: bool,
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

    /// The sources an uncaught error's report reads, by file id: every loaded
    /// file and each REPL snippet.
    pub fn sources(&self) -> &SourceTable {
        &self.sources
    }

    /// Registers the text of file `file_id`, split as the compiler splits it.
    fn set_source(&mut self, file_id: u32, path: &str, source: &str) {
        self.sources
            .set(file_id, path, dc::split_source_lines(source));
    }

    /// A fresh session with only the runtime natives (builtins + stdlib) registered.
    pub fn new() -> Interp {
        let mut interp = Interp {
            callables: Vec::new(),
            classes: Vec::new(),
            home_of: Vec::new(),
            scopes: Vec::new(),
            builtin_ids: HashMap::new(),
            module_fn_ids: HashMap::new(),
            sources: SourceTable::default(),
            depth: 0,
            unsited: false,
            pending_module_error: None,
            session_consts: Vec::new(),
            units: Vec::new(),
            module_ids: HashMap::new(),
        };
        interp.reserve_file(0, REPL_PATH, 0);
        interp.register_natives();
        interp
    }

    /// Makes room for file `fid` and names it; its scope starts empty.
    fn reserve_file(&mut self, fid: u32, path: &str, home: u32) {
        let at = fid as usize;
        while self.home_of.len() <= at {
            self.home_of.push(self.home_of.len() as u32);
            self.scopes.push(FileScope::default());
        }
        self.home_of[at] = home;
        self.sources.set_path(fid, path);
    }

    fn next_fid(&self) -> u32 {
        self.home_of.len() as u32
    }

    /// The scope file `fid`'s top-level names live in.
    fn scope_of(&self, fid: u32) -> &FileScope {
        &self.scopes[self.home_of[fid as usize] as usize]
    }

    fn scope_of_mut(&mut self, fid: u32) -> &mut FileScope {
        let home = self.home_of[fid as usize] as usize;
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

    /// Locates a failure of the operation at `span` in its error's stack, as
    /// the compiled program's site table does.
    fn at<T>(&self, result: DogeResult<T>, cx: Ctx, span: dc::Span) -> DogeResult<T> {
        result.map_err(|err| self.locate(err, cx, span))
    }

    /// [`Self::at`] for a failure of the statement itself, at its
    /// `error_span`, worked out only when it fails.
    fn at_stmt<T>(&self, result: DogeResult<T>, cx: Ctx, stmt: &dc::Stmt) -> DogeResult<T> {
        result.map_err(|err| self.locate(err, cx, stmt.error_span()))
    }

    #[cold]
    fn locate(&self, err: DogeError, cx: Ctx, span: dc::Span) -> DogeError {
        if self.unsited {
            return err;
        }
        let func = cx.func.map_or("", |func| &func.label);
        err.at(Frame {
            file: cx.fid,
            line: span.line,
            col: span.col,
            end_line: span.end_line,
            end_col: span.end_col,
            func: func.to_string().into(),
        })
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
            self.set_source(file.file_id, &file.path, &file.source);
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

    /// Run a module's constant initializers in its own scope during integration.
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
