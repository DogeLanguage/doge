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
mod resolve;
mod semver;
mod session;
mod stdlib;
mod symbols;
mod token;

pub use ast::{
    child_funcdefs, class_const_decls, class_const_key, dump, for_each_child_block, for_each_expr,
    hoisted_names, imported_name, lambdas, self_append, top_level_uses, Alias, BinOp, BindError,
    BindPlan, Catch, CompClause, CompFor, CompKind, Expr, FormatSpec, FrameLayout, FuncDefRef,
    InterpPart, LambdaRef, Param, Params, Parent, Res, Script, Slot, Stmt, UnOp,
};
pub use builtins::{builtin, is_builtin, BuiltinFn, BuiltinShape, NativeSignature, BUILTINS};
pub use check::check_snippet;
pub use complete::{complete, complete_in_project, Completion, CompletionKind, Surroundings};
pub use diagnostics::{
    arity_phrase, best_match, codes, explain, index_keys, split_source_lines, Code, Diagnostic,
    DiagnosticData, Diagnostics, Label, Severity, Suggestion, ERROR_LIMIT,
};
pub use keywords::keyword_names;
pub use lexer::{report_lines, Lead, LineLexer, LineStart};
pub use manifest::{
    check_package_name, Dependency, DependencySource, GitRev, Manifest, MANIFEST_NAME,
};
pub use modules::{
    load_program, load_program_with_deps, load_program_with_overlay, load_snippet_modules,
    single_file_program, Program, ProgramFile,
};
pub use navigate::{
    hover, outline, ImportOf, Navigation, Occurrence, OutlineItem, Symbol, SymbolKind, Target,
};
pub use parser::{parse_repl, ReplParse, FRONT_END_STACK_BYTES, MAX_NESTING};
pub use project::{
    discover_root, entry_script, read_manifest, resolve_project, DependencyMap, FetchError,
    ResolvedPackage,
};
pub use resolve::{resolve_snippet, FileNames, GlobalSlot};
pub use session::{ClassInfo, FuncInfo, ModuleInfo, SessionScope};
pub use stdlib::{module as stdlib_module, Module, ModuleFn, MODULES, PACK_ZOOM_RUNTIME_FN};
pub use symbols::walk_ancestry;
pub use symbols::{const_names, error_init_params, BUILTIN_CLASSES, ERROR_ATTRIBUTES};
pub use token::Span;

/// Lex and parse `source` (named `path` for diagnostics) into a [`Script`], or
/// every syntax error in it.
pub fn parse(path: &str, source: &str) -> Result<Script, Diagnostics> {
    parser::parse(path, source)
}

/// Check a single-file [`Script`]: every error and warning, in source order.
pub fn check(path: &str, source: &str, script: &Script) -> Diagnostics {
    check::check(path, source, script)
}

/// Format `source` (named `path` for diagnostics) to canonical Doge style, or its
/// syntax errors if it does not parse. Comments are preserved; the token stream
/// is never changed.
pub fn format(path: &str, source: &str) -> Result<String, Diagnostics> {
    fmt::format(path, source)
}

/// Check a single-file [`Script`] (stdlib imports only) and generate its complete
/// Rust source file, or every error it fails with. Warnings never stop it.
pub fn generate(path: &str, source: &str, script: &Script) -> Result<String, Diagnostics> {
    let program = modules::single_file_program(path, source, script.clone())?;
    let diags = check::check_program(&program);
    if diags.has_errors() {
        return Err(diags);
    }
    Ok(codegen::generate_program(&program))
}

/// Load the entry script and every `.doge` module it transitively imports, or
/// every syntax and import error found across them.
pub fn load(entry_path: &str, entry_source: &str) -> Result<Program, Diagnostics> {
    modules::load_program(entry_path, entry_source)
}

/// Every error and warning in a loaded program, ordered by file and position.
/// Code may be generated only when it [`has no errors`](Diagnostics::has_errors).
pub fn check_program(program: &Program) -> Diagnostics {
    check::check_program(program)
}

/// Generate one Rust source file wiring together every file in a [`Program`]
/// whose [`check_program`] found no error. Every compile error is the checker's:
/// generating a program that has one panics as a compiler bug.
pub fn generate_program(program: &Program) -> String {
    codegen::generate_program(program)
}
