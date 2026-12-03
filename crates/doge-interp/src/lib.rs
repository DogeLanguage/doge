//! Doge's tree-walking interpreter: evaluates a checked AST through
//! `doge-runtime`, so it behaves exactly like the compiled program without a
//! rustc build. The examples parity suite enforces that.
//!
//! This crate is an internal component of the `doge` CLI
//! ([`dogelang`](https://crates.io/crates/dogelang)), published only so `cargo install dogelang`
//! can build it. It has no stable API: anything may change in any release.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use doge_compiler as dc;
use doge_runtime::{DogeError, DogeResult, ErrorKind, Frame, SourceTable, Value};

mod analyze;
mod call;
mod exec;
mod expr;
mod natives;
mod pack;
#[cfg(test)]
mod tests;

pub use dc::{ClassInfo, FuncInfo, ReplParse, SessionScope};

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

/// A resolved `so` import; `User` holds the module's file id.
#[derive(Clone, Copy)]
enum ModuleRef {
    Stdlib(&'static dc::Module),
    User(u32),
}

#[derive(Default)]
struct FileScope {
    globals: Scope,
    imports: HashMap<String, ModuleRef>,
    /// The `fn_id` of each function defined inside a top-level block.
    block_funcs: HashMap<String, usize>,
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
    file_scopes: Vec<FileScope>,
    /// Indexed by file id: top-level function name to `fn_id`.
    file_funcs: Vec<HashMap<String, usize>>,
    /// Indexed by file id: class name to `class_id`.
    file_class_ids: Vec<HashMap<String, u32>>,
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
    /// Shared so a `pack.zoom` pup can rebuild a fresh interpreter over the same
    /// files on its own thread. `None` in a REPL session, so `pack.zoom` is
    /// unavailable there.
    program: Option<Arc<dc::Program>>,
}

impl Default for Interp {
    fn default() -> Self {
        Interp::new()
    }
}

impl Interp {
    /// Integrate a loaded program and run its entry file to completion.
    pub fn run(&mut self, program: Arc<dc::Program>) -> DogeResult<()> {
        self.program = Some(program.clone());
        self.integrate_program(&program);
        self.run_entry(&program)
    }

    /// Integrate a loaded program *without* running its entry body: the setup the
    /// test runner needs before it drives individual `test`-prefixed functions with
    /// [`call_entry_function`](Self::call_entry_function). A module constant
    /// initializer that failed during integration surfaces here.
    pub fn prepare(&mut self, program: Arc<dc::Program>) -> DogeResult<()> {
        self.program = Some(program.clone());
        self.integrate_program(&program);
        if let Some(err) = self.pending_module_error.take() {
            return Err(err);
        }
        // The entry file's own constants aren't in `init_order`, and tests read them.
        let entry_consts = program.files[0].script.stmts.clone();
        self.init_module(&entry_consts, 0)
    }

    /// The sources an uncaught error's report reads, by file id.
    pub fn sources(&self) -> &SourceTable {
        &self.sources
    }

    /// Registers the text of file `file_id` (a REPL session registers each
    /// snippet), split with `doge_compiler::split_source_lines`.
    pub fn set_source(&mut self, file_id: u32, path: &str, source: &str) {
        self.sources
            .set(file_id, path, dc::split_source_lines(source));
    }

    /// A fresh session with only the runtime natives (builtins + stdlib) registered.
    pub fn new() -> Interp {
        let mut interp = Interp {
            callables: Vec::new(),
            classes: Vec::new(),
            file_scopes: vec![FileScope::default()],
            file_funcs: vec![HashMap::new()],
            file_class_ids: vec![HashMap::new()],
            builtin_ids: HashMap::new(),
            module_fn_ids: HashMap::new(),
            sources: SourceTable::default(),
            depth: 0,
            unsited: false,
            pending_module_error: None,
            session_consts: Vec::new(),
            program: None,
        };
        interp.sources.set_path(0, REPL_PATH);
        interp.register_natives();
        interp
    }

    fn globals(&self, fid: u32) -> Scope {
        self.file_scopes[fid as usize].globals.clone()
    }

    fn import_ref(&self, fid: u32, name: &str) -> Option<ModuleRef> {
        self.file_scopes[fid as usize].imports.get(name).copied()
    }

    fn lookup(&self, cx: Ctx, name: &str) -> Option<Cell> {
        if let Some(c) = cx.frame.borrow().get(name) {
            return Some(c.clone());
        }
        self.global(cx.fid, name)
    }

    fn global(&self, fid: u32, name: &str) -> Option<Cell> {
        self.file_scopes[fid as usize]
            .globals
            .borrow()
            .get(name)
            .cloned()
    }

    fn class_id_in(&self, fid: u32, name: &str) -> Option<u32> {
        self.file_class_ids[fid as usize].get(name).copied()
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
        // File 0 already has a scope: the session's entry globals.
        for file in &program.files {
            let fid = file.file_id as usize;
            while self.file_scopes.len() <= fid {
                self.file_scopes.push(FileScope::default());
                self.file_funcs.push(HashMap::new());
                self.file_class_ids.push(HashMap::new());
            }
            self.set_source(file.file_id, &file.path, &file.source);
            self.resolve_imports(file);
        }
        for file in &program.files {
            self.analyze_file(&file.script.stmts, file.file_id);
            self.hoist_file(&file.script.stmts, file.file_id);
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

    fn resolve_imports(&mut self, file: &dc::ProgramFile) {
        let fid = file.file_id as usize;
        for (name, module) in &file.stdlib_imports {
            self.file_scopes[fid]
                .imports
                .insert(name.clone(), ModuleRef::Stdlib(module));
        }
        for (name, target) in &file.user_imports {
            self.file_scopes[fid]
                .imports
                .insert(name.clone(), ModuleRef::User(*target));
        }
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

    /// The session's accumulated top-level scope, for seeding the checker of the
    /// next snippet. Built from live interpreter state so the checker and runtime
    /// never disagree about what is in scope: a function counts only while its
    /// name still holds it, and a class or import only while no variable of the
    /// same name shadows it.
    pub fn session_scope(&self) -> SessionScope {
        let entry = &self.file_scopes[0];
        let cells = entry.globals.borrow();
        let mut globals: Vec<String> = cells.keys().cloned().collect();
        globals.extend(entry.imports.keys().cloned());
        globals.extend(self.file_class_ids[0].keys().cloned());
        let funcs = self.file_funcs[0]
            .iter()
            .filter(|(name, id)| {
                cells.get(*name).is_some_and(|cell| {
                    matches!(&*cell.borrow(), Value::Function(f) if f.fn_id as usize == **id)
                })
            })
            .map(|(name, id)| self.func_info(name, *id))
            .collect();
        let classes = self.file_class_ids[0]
            .iter()
            .filter(|(name, _)| !cells.contains_key(*name))
            .map(|(name, id)| {
                let data = &self.classes[*id as usize];
                ClassInfo {
                    name: name.clone(),
                    parent: data.parent.map(|p| self.classes[p as usize].name.clone()),
                    methods: data
                        .methods
                        .iter()
                        .map(|(method, template)| func_info(method, template))
                        .collect(),
                }
            })
            .collect();
        let modules = entry
            .imports
            .keys()
            .filter(|name| !cells.contains_key(*name))
            .cloned()
            .collect();
        SessionScope {
            globals,
            consts: self.session_consts.clone(),
            classes,
            funcs,
            modules,
        }
    }

    fn func_info(&self, name: &str, fn_id: usize) -> FuncInfo {
        let Callable::User(template) = self.callables[fn_id].as_ref() else {
            unreachable!("compiler bug: a top-level function id points at a native");
        };
        func_info(name, template)
    }

    /// Evaluate one checked REPL snippet in the session: integrate its definitions,
    /// run its statements, and return the value of a trailing bare expression for
    /// the prompt to echo (`None` when the last statement is not a bare expression).
    pub fn eval_snippet(&mut self, path: &str, script: &dc::Script) -> DogeResult<Option<Value>> {
        self.sources.set_path(0, path);
        let globals = self.globals(0);
        let cx = Ctx::top(&globals, 0);
        for stmt in &script.stmts {
            if let dc::Stmt::Import { module, span, .. } = stmt {
                let imported = self.register_repl_import(module);
                self.at(imported, cx, *span)?;
            }
        }
        self.analyze_file(&script.stmts, 0);
        self.hoist_file(&script.stmts, 0);

        let count = script.stmts.len();
        for (i, stmt) in script.stmts.iter().enumerate() {
            match stmt {
                dc::Stmt::FuncDef { .. } | dc::Stmt::ObjDef { .. } | dc::Stmt::Import { .. } => {}
                dc::Stmt::ExprStmt { expr } if i + 1 == count => {
                    return Ok(Some(self.eval(expr, cx)?));
                }
                dc::Stmt::ConstDecl { name, .. } => {
                    self.exec_stmt(stmt, cx)?;
                    if !self.session_consts.iter().any(|c| c == name) {
                        self.session_consts.push(name.clone());
                    }
                }
                _ => {
                    self.exec_stmt(stmt, cx)?;
                }
            }
        }
        Ok(None)
    }

    fn register_repl_import(&mut self, module: &str) -> DogeResult<()> {
        if self.file_scopes[0].imports.contains_key(module) {
            return Ok(());
        }
        match dc::stdlib_module(module) {
            Some(m) => {
                self.file_scopes[0]
                    .imports
                    .insert(module.to_string(), ModuleRef::Stdlib(m));
                Ok(())
            }
            None => Err(DogeError::new(
                ErrorKind::ValueError,
                format!(
                    "the repl can import only stdlib modules, not {module}: run the file with doge bark <script>.doge to use it"
                ),
            )),
        }
    }
}

fn func_info(name: &str, template: &Template) -> FuncInfo {
    FuncInfo {
        name: name.to_string(),
        params: template.params.clone(),
    }
}
