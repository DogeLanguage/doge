//! The Doge compiler front end and Rust code generator: keywords, lexer, parser, AST, checks,
//! diagnostics, formatter, completion, and codegen from `.doge` source to Rust.
//!
//! This crate is an internal component of the `doge` CLI
//! ([`dogelang`](https://crates.io/crates/dogelang)), published only so `cargo install dogelang`
//! can build it. It has no stable API: anything may change in any release.

mod ast;
mod builtins;
mod check;
mod codegen;
mod complete;
mod diagnostics;
mod fmt;
mod keywords;
mod lexer;
mod manifest;
mod modules;
mod navigate;
mod parser;
mod project;
mod semver;
mod stdlib;
mod symbols;
mod token;

pub use ast::{
    capture_layout, celled_locals, child_funcdefs, dump, free_names, hoisted_names, self_append,
    BinOp, BindError, BindPlan, CaptureLayout, Expr, FuncDefRef, InterpPart, Param, Params, Script,
    Slot, Stmt, UnOp,
};
pub use builtins::{builtin, is_builtin, BuiltinFn, BuiltinShape, BUILTINS};
pub use check::{check_snippet, ClassInfo, FuncInfo, SessionScope, KEYWORD_DYNAMIC_MESSAGE};
pub use complete::{complete, Completion, CompletionKind};
pub use diagnostics::{
    arity_phrase, codes, explain, index_keys, render_source_line, split_source_lines, use_color,
    Code, Diagnostic, DiagnosticData, Label, Severity,
};
pub use keywords::keyword_names;
pub use manifest::{
    check_package_name, Dependency, DependencySource, GitRev, Manifest, MANIFEST_NAME,
};
pub use modules::{
    load_program, load_program_with_deps, load_program_with_overlay, single_file_program, Program,
    ProgramFile,
};
pub use navigate::{
    hover, outline, ImportOf, Navigation, Occurrence, OutlineItem, Symbol, SymbolKind, Target,
};
pub use parser::{parse_repl, ReplParse, FRONT_END_STACK_BYTES, MAX_NESTING};
pub use project::{discover_root, read_manifest, resolve_project, DependencyMap, FetchError};
pub use stdlib::{module as stdlib_module, Module, ModuleFn, MODULES, PACK_ZOOM_RUNTIME_FN};
pub use symbols::walk_ancestry;
pub use token::Span;

/// Lex and parse `source` (named `path` for diagnostics) into a [`Script`].
pub fn parse(path: &str, source: &str) -> Result<Script, Diagnostic> {
    parser::parse(path, source)
}

pub fn check(path: &str, source: &str, script: &Script) -> Result<(), Diagnostic> {
    check::check(path, source, script)
}

/// Format `source` (named `path` for diagnostics) to canonical Doge style, or a
/// diagnostic if it does not parse. Comments are preserved; the token stream is
/// never changed.
pub fn format(path: &str, source: &str) -> Result<String, Diagnostic> {
    fmt::format(path, source)
}

/// Check a single-file [`Script`] (stdlib imports only) and generate its complete
/// Rust source file, or the first diagnostic it fails with.
pub fn generate(path: &str, source: &str, script: &Script) -> Result<String, Diagnostic> {
    let program = modules::single_file_program(path, source, script.clone())?;
    check::check_program(&program)?;
    Ok(codegen::generate_program(&program))
}

/// Load the entry script and every `.doge` module it transitively imports.
pub fn load(entry_path: &str, entry_source: &str) -> Result<Program, Diagnostic> {
    modules::load_program(entry_path, entry_source)
}

pub fn check_program(program: &Program) -> Result<(), Diagnostic> {
    check::check_program(program)
}

/// Generate one Rust source file wiring together every file in a [`Program`] that
/// passed [`check_program`]. Every compile error is the checker's: generating an
/// unchecked program that has one panics as a compiler bug.
pub fn generate_program(program: &Program) -> String {
    codegen::generate_program(program)
}
