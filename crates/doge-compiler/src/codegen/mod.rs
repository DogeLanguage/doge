pub(super) use std::cell::{Cell, RefCell};
pub(super) use std::collections::{HashMap, HashSet};

pub(super) use crate::ast::{
    contains_call, self_append, BinOp, Catch, Expr, FormatSpec, FrameLayout, InterpPart, Params,
    Res, Slot, Stmt, UnOp,
};
pub(super) use crate::builtins::BuiltinShape;
pub(super) use crate::modules::Program;
pub(super) use crate::stdlib::Module;
pub(super) use crate::symbols::{Class, FileTable, ProgramIndex, ERROR_CLASS};
pub(super) use crate::token::Span;

mod analysis;
mod assign;
mod callable;
mod calls;
mod classes;
mod control;
mod dispatch;
mod expr;
mod flatten;
mod names;
mod program;
mod scoped;
mod stmt;
#[cfg(test)]
mod tests;
mod zoom;

use analysis::*;
use assign::{Bind, Names};
use classes::any_class_const;
use control::Cleanup;
use flatten::{later_may_fail, may_fail, part_may_fail, sequence, vec_literal};
use names::*;
use zoom::emit_zoom_table;

/// Turn a [`Program`] that passed `check_program` into a complete Rust source
/// file. Every user-facing error is the checker's; codegen only panics, as a
/// compiler bug, when that contract is broken.
pub fn generate_program(program: &Program) -> String {
    let files = program
        .files
        .iter()
        .map(|f| FileText {
            path: f.shown_path.clone(),
            lines: crate::report_lines(&f.source),
        })
        .collect();
    let codegen = Codegen { files };
    codegen.program(program)
}

/// The path and source lines of one program file, indexed by `file_id`.
struct FileText {
    path: String,
    lines: Vec<String>,
}

/// The `doge-runtime` function that implements a binary operator. The
/// short-circuit `and`/`or` are emitted inline, never as a call.
/// Whether the runtime function for `op` takes the engine: `+` and the
/// comparisons can run a `show` or `equals` hook.
pub(super) fn takes_engine(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Add | BinOp::Eq | BinOp::NotEq | BinOp::In | BinOp::NotIn
    )
}

pub(super) fn binop_call(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "add",
        BinOp::Sub => "sub",
        BinOp::Mul => "mul",
        BinOp::Div => "div",
        BinOp::FloorDiv => "floordiv",
        BinOp::Rem => "rem",
        BinOp::Pow => "pow",
        BinOp::BitAnd => "bitand",
        BinOp::BitOr => "bitor",
        BinOp::BitXor => "bitxor",
        BinOp::Shl => "shl",
        BinOp::Shr => "shr",
        BinOp::Eq => "eq",
        BinOp::NotEq => "ne",
        BinOp::Lt => "lt",
        BinOp::LtEq => "le",
        BinOp::Gt => "gt",
        BinOp::GtEq => "ge",
        BinOp::In => "in_",
        BinOp::NotIn => "not_in",
        BinOp::And | BinOp::Or => {
            unreachable!("compiler bug: and/or are emitted inline, not as a call")
        }
    }
}

struct Codegen {
    /// One entry per file, indexed by `file_id`. `files[0]` is the entry.
    files: Vec<FileText>,
}

/// The mutable state threaded through one function's (or `run`'s) emission.
struct Emit<'a> {
    index: &'a ProgramIndex,
    /// The file whose code is currently being emitted: selects name-mangling
    /// and which table resolves bare names, calls, and imports.
    file_id: u32,
    /// The whole-script function analysis: capture info and value ids.
    analysis: &'a Analysis,
    /// Set once any method-call site is compiled, so `call_method` is emitted.
    uses_method_call: Cell<bool>,
    /// Set once any call through a value is compiled, so `call_value` is emitted.
    uses_call_value: Cell<bool>,
    /// Set once a builtin that needs the engine is compiled (`sorted`, `isa`),
    /// so `DISPATCH` is emitted for it.
    uses_engine: Cell<bool>,
    /// Whether some class of the program defines a `show` or `equals` hook.
    hooks: bool,
    /// Set once any bare `obj.name` value read is compiled, so `class_has_method`
    /// (the bound-method gate) is emitted.
    uses_attr_read: Cell<bool>,
    /// Set once an `obj.name` read or write of a class constant's name is
    /// compiled, so `class_const` and `class_has_const` are emitted.
    uses_class_consts: Cell<bool>,
    /// Set once a method call of a class constant's name is compiled, so
    /// `call_member` is emitted.
    uses_member_call: Cell<bool>,
    /// Set once the program constructs a built-in error class or defines a class
    /// inheriting one, so their constructors and `Error.init` are emitted.
    uses_builtin_classes: Cell<bool>,
    /// The built-in classes whose constructor a call names directly.
    builtin_ctors: RefCell<HashSet<u32>>,
    /// Set once a `pack.zoom` call is compiled, so the pup trampoline
    /// (`snapshot_env` + `pup_entry`) is emitted.
    uses_pup_entry: Cell<bool>,
    /// Every `fn_id` turned into a `Value::function` somewhere: the function
    /// arms the dispatch table must carry.
    materialized: RefCell<HashSet<u32>>,
    /// Monotonic per-file counter naming `'pN` try labels, `attemptN` binders,
    /// and `'lN` loop labels.
    counter: Cell<u32>,
    /// Enclosing `pls` labels, innermost last: a fallible call diverts to the
    /// last one instead of `?`-ing out of the function.
    try_stack: Vec<u32>,
    /// Enclosing loop labels, innermost last: `bork`/`continue` target the last.
    loop_stack: Vec<u32>,
    /// Enclosing `pls` blocks with an `anyway`, innermost last: a jump out of
    /// the last one runs its cleanup first.
    cleanup_stack: Vec<Cleanup>,
    /// The function being emitted as a stack frame names it (`Shibe.speak`);
    /// empty at a file's top level.
    func_label: String,
    /// Every site a failure is located at, the program's `SITES` table.
    sites: RefCell<Interned>,
    /// The program's constant pools.
    constants: RefCell<Constants>,
    /// Which site a fallible call emitted now reports.
    site_mode: Cell<SiteMode>,
    /// The chain link currently held in the `chain` local, emitted as that name.
    chain_head: Cell<Option<*const Expr>>,
}

/// Where a failing call is located in its error's stack.
#[derive(Clone, Copy)]
enum SiteMode {
    /// At the expression or statement that failed.
    Own,
    /// At this call: a parameter default is part of the call that needed it.
    Call(Span),
    /// Nowhere yet: a dispatch arm runs no user code of its own, and the call
    /// through a value that reached it supplies the site.
    Unsited,
}

/// Entries of an emitted table (`SITES`, the constant pools), each emitted once
/// however many uses share it.
#[derive(Default)]
struct Interned {
    entries: Vec<String>,
    index: HashMap<String, usize>,
}

impl Interned {
    /// The position of `entry`, added at the end when it is new.
    fn intern(&mut self, entry: String) -> usize {
        if let Some(&at) = self.index.get(&entry) {
            return at;
        }
        let at = self.entries.len();
        self.entries.push(entry.clone());
        self.index.insert(entry, at);
        at
    }
}

/// The literals built once per thread instead of at every evaluation: Str text,
/// and the digits of each Int too large for an `i64`.
#[derive(Default)]
struct Constants {
    strs: Interned,
    ints: Interned,
}

impl Emit<'_> {
    /// The argument that hands a runtime call that only a `show` or `equals`
    /// hook needs an engine: the program's, when some class defines a hook
    /// (every operand before it must then own its value, since the engine takes
    /// the whole `env`), else `NoHooks`.
    fn engine(&self) -> &'static str {
        if !self.hooks {
            return "&mut NoHooks";
        }
        self.uses_engine.set(true);
        "&mut DISPATCH.engine(&mut *env)"
    }

    /// Whether evaluating `expr` needs the whole `env`, so an operand read before
    /// it must own its value: it calls something, or hands a hook the engine.
    fn takes_env(&self, expr: &Expr) -> bool {
        contains_call(expr) || (self.hooks && hands_engine(expr))
    }

    fn table(&self) -> &FileTable {
        self.index.file(self.file_id)
    }

    /// The class `name` means in the file currently being emitted: one it
    /// defines, else a built-in class. Two files may each define a `Shibe`.
    fn class(&self, name: &str) -> Option<&Class> {
        self.index.class_named(self.file_id, name)
    }

    /// The module `expr` names, when it is a name the resolver bound to one.
    fn import(&self, expr: &Expr) -> Option<Import> {
        let Expr::Ident {
            name,
            res: Res::Module,
            ..
        } = expr
        else {
            return None;
        };
        match self.table().stdlib_imports.get(name) {
            Some(module) => Some(Import::Stdlib(module)),
            None => self
                .table()
                .user_imports
                .get(name)
                .copied()
                .map(Import::User),
        }
    }
}

/// What a module name refers to.
#[derive(Clone, Copy)]
enum Import {
    Stdlib(&'static Module),
    /// A user module, by its file id.
    User(u32),
}

impl Codegen {
    /// Move emission to `file_id`: the file whose scope and name-mangling `emit`
    /// uses.
    fn enter_file(&self, emit: &mut Emit, file_id: u32) {
        emit.file_id = file_id;
    }

    /// The site table, then each file's embedded source lines and the `FILES`
    /// index an uncaught error's report reads, so it never shows a Rust backtrace.
    fn emit_source_tables(&self, sites: &Interned, out: &mut String) {
        out.push_str(&format!(
            "static SITES: [Frame; {}] = [\n",
            sites.entries.len()
        ));
        for entry in &sites.entries {
            out.push_str(&format!("    {entry},\n"));
        }
        out.push_str("];\n");
        for (id, file) in self.files.iter().enumerate() {
            out.push_str(&format!("static L{id}: &[&str] = &[\n"));
            for line in &file.lines {
                out.push_str(&format!("    \"{}\",\n", escape_str(line)));
            }
            out.push_str("];\n");
        }
        out.push_str("static FILES: &[(&str, &[&str])] = &[\n");
        for (id, file) in self.files.iter().enumerate() {
            out.push_str(&format!("    (\"{}\", L{id}),\n", escape_str(&file.path)));
        }
        out.push_str("];\n\n");
    }

    /// The `Env` struct and `main`, which runs the program through the runtime's
    /// `run_main` (sources, panic hook, arguments, big stack) and hands its result to
    /// `finish_run` with the program's sources.
    fn emit_env_and_main(&self, env_fields: &[program::EnvField], out: &mut String) {
        out.push_str("struct Env {\n");
        out.push_str("    depth: usize,\n");
        for field in env_fields {
            let kind = if field.cell { "Cell" } else { "Value" };
            out.push_str(&format!("    {}: Option<{kind}>,\n", field.name));
        }
        out.push_str("}\n\n");

        out.push_str("fn main() -> std::process::ExitCode {\n");
        out.push_str("    run_main(FILES, || {\n");
        out.push_str("        let mut env = Env {\n");
        out.push_str("            depth: 0,\n");
        for field in env_fields {
            out.push_str(&format!("            {}: None,\n", field.name));
        }
        out.push_str("        };\n");
        out.push_str("        let result = run(&mut env);\n");
        out.push_str("        finish_run(result, FILES)\n");
        out.push_str("    })\n");
        out.push_str("}\n\n");
    }

    /// Look up a definition's capture analysis by its `(file_id, span)` key.
    /// Cloned because the borrow would otherwise conflict with mutating `emit`
    /// while emitting.
    fn fn_info(&self, emit: &Emit, span: Span) -> FnInfoView {
        let info = emit
            .analysis
            .fn_info
            .get(&(emit.file_id, span))
            .expect("compiler bug: definition was not analyzed");
        FnInfoView {
            name: info.name.clone(),
            params: info.params.clone(),
            body: info.body.clone(),
            frame: info.frame.clone(),
        }
    }
}

/// Whether `expr` holds an operation that gives a `show` or `equals` hook the
/// engine ([`Emit::engine`]): an interpolation hole, `==`, `!=`, `in`, `not in`.
fn hands_engine(expr: &Expr) -> bool {
    match expr {
        Expr::StrInterp { parts, .. }
            if parts
                .iter()
                .any(|part| matches!(part, InterpPart::Expr(..))) =>
        {
            true
        }
        Expr::Binary {
            op: BinOp::Eq | BinOp::NotEq | BinOp::In | BinOp::NotIn,
            ..
        } => true,
        Expr::Lambda { .. } => false,
        _ => crate::ast::child_exprs(expr).into_iter().any(hands_engine),
    }
}
