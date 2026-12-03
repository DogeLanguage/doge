pub(super) use std::collections::{HashMap, HashSet};

pub(super) use crate::ast::{for_each_child_block, Expr, InterpPart, Params, Script, Stmt};
pub(super) use crate::diagnostics::Diagnostic;
pub(super) use crate::modules::Program;
pub(super) use crate::token::Span;

use crate::symbols::{walk_ancestry, ProgramIndex};

mod calls;
mod headlines;
mod resolve;
mod scopes;
mod session;
mod stmt;
#[cfg(test)]
mod tests;

use calls::CallSite;
pub use calls::KEYWORD_DYNAMIC_MESSAGE;
use headlines::NAME_TWICE;
use resolve::Resolver;
pub use session::{ClassInfo, FuncInfo, SessionScope};

/// Check every file in a program. Each file is first checked in its own scope (a
/// module's functions see only that module's names), and a non-entry module gets
/// the extra "defines things only" rule on top. Then every file's names and calls
/// resolve against one index of the whole program, so a call into another file
/// is checked like a local one.
pub fn check_program(program: &Program) -> Result<(), Diagnostic> {
    let lines: Vec<Vec<String>> = program
        .files
        .iter()
        .map(|file| crate::diagnostics::split_source_lines(&file.source))
        .collect();
    for (file, lines) in program.files.iter().zip(&lines) {
        check_scopes(&file.path, lines, &file.script, &SessionScope::empty())?;
        if !file.is_entry {
            check_module_defs_only(&file.path, lines, &file.script)?;
        }
    }
    let index = ProgramIndex::build(program);
    for (file, lines) in program.files.iter().zip(&lines) {
        let resolver = Resolver {
            index: &index,
            file_id: file.file_id,
            path: &file.path,
            lines,
        };
        resolver.file(&file.script)?;
    }
    Ok(())
}

/// A module file may only *define* things — functions, objects, constants, and
/// imports. A loose statement would have to run at import time, which doge modules
/// never do.
fn check_module_defs_only(path: &str, lines: &[String], script: &Script) -> Result<(), Diagnostic> {
    let make = |span: Span, message: String| {
        let source_line = crate::diagnostics::source_line(lines, span.line);
        Diagnostic::new(path, span.line, span.col, source_line, message)
    };

    for stmt in &script.stmts {
        match stmt {
            Stmt::FuncDef { .. }
            | Stmt::ObjDef { .. }
            | Stmt::ConstDecl { .. }
            | Stmt::Import { .. } => {}
            other => {
                return Err(make(
                    other.span(),
                    "a module only defines things — this statement would have to run".to_string(),
                )
                .with_headline("very loose. much module.")
                .with_hint("wrap it in a such …: function, or move it to your main script"));
            }
        }
    }
    Ok(())
}

/// Run every semantic check over a single `script`. `path`/`source` are only used
/// to render diagnostics against the original text. With no loader, only its
/// stdlib imports name modules; use [`check_program`] for a loaded program.
pub fn check(path: &str, source: &str, script: &Script) -> Result<(), Diagnostic> {
    check_snippet(path, source, script, &SessionScope::empty())
}

/// Check a REPL snippet against a session's accumulated scope. Identical to
/// [`check`] but with `session`'s names pre-declared: top-level references to
/// earlier snippets resolve, calls to their functions and objects are checked like
/// any other, and a snippet may redefine a name an earlier one introduced (only
/// the current snippet is checked for duplicate definitions). Constant
/// reassignment and undeclared-name use stay errors.
pub fn check_snippet(
    path: &str,
    source: &str,
    script: &Script,
    session: &SessionScope,
) -> Result<(), Diagnostic> {
    let lines = crate::diagnostics::split_source_lines(source);
    check_scopes(path, &lines, script, session)?;
    let index = session::snippet_index(script, session);
    let resolver = Resolver {
        index: &index,
        file_id: 0,
        path,
        lines: &lines,
    };
    resolver.file(script)
}

/// The scope checks over one file: names declared before use, unique
/// definitions, constants, control flow, and the inheritance graph.
fn check_scopes(
    path: &str,
    lines: &[String],
    script: &Script,
    session: &SessionScope,
) -> Result<(), Diagnostic> {
    let mut checker = Checker {
        path,
        lines,
        globals: session.globals.iter().cloned().collect(),
        consts: session.consts.iter().cloned().collect(),
        classes: session
            .classes
            .iter()
            .map(|c| {
                (
                    c.name.clone(),
                    ClassSig {
                        parent: c.parent.clone(),
                        // A prior snippet's class carries no span in this source;
                        // it was validated when first entered, so an inheritance
                        // error can only originate from a class in this snippet.
                        span: Span { line: 0, col: 0 },
                    },
                )
            })
            .collect(),
    };

    // Pre-pass: every top-level name, and the top-level constants.
    for stmt in &script.stmts {
        match stmt {
            Stmt::FuncDef { name, .. } => {
                checker.globals.insert(name.clone());
            }
            Stmt::ObjDef {
                name, parent, span, ..
            } => {
                checker.globals.insert(name.clone());
                checker.classes.insert(
                    name.clone(),
                    ClassSig {
                        parent: parent.clone(),
                        span: *span,
                    },
                );
            }
            Stmt::Decl { names, rest, .. } => {
                for name in names {
                    checker.globals.insert(name.clone());
                }
                if let Some(rest) = rest {
                    checker.globals.insert(rest.clone());
                }
            }
            Stmt::Import { module, .. } => {
                checker.globals.insert(module.clone());
            }
            Stmt::ConstDecl { name, .. } => {
                checker.globals.insert(name.clone());
                checker.consts.insert(name.clone());
            }
            // Introduce no top-level name; listed explicitly so a new statement
            // that should be a global cannot be silently skipped here.
            Stmt::Assign { .. }
            | Stmt::Bark { .. }
            | Stmt::If { .. }
            | Stmt::For { .. }
            | Stmt::While { .. }
            | Stmt::Try { .. }
            | Stmt::Return { .. }
            | Stmt::Bonk { .. }
            | Stmt::Amaze { .. }
            | Stmt::Bork { .. }
            | Stmt::Continue { .. }
            | Stmt::ExprStmt { .. } => {}
        }
    }

    checker.check_unique_toplevel(script)?;
    checker.check_inheritance()?;

    let mut ctx = Ctx {
        // Prior-session names are in scope at the top level from the first line;
        // this snippet's own names are added by `check_stmt` as it reaches them,
        // preserving declare-before-use *within* the snippet.
        locals: session.globals.iter().cloned().collect(),
        in_function: false,
        loop_depth: 0,
    };
    checker.check_stmts(&script.stmts, &mut ctx)
}

struct Checker<'a> {
    path: &'a str,
    lines: &'a [String],
    /// All top-level names — visible from inside any function body.
    globals: HashSet<String>,
    /// Names bound with `so … =` — reassigning any of them is an error.
    consts: HashSet<String>,
    /// Object definitions in this file, by name, with their parent, for validating
    /// the inheritance graph.
    classes: HashMap<String, ClassSig>,
}

/// One class's inheritance-relevant signature: the parent it names (if any).
struct ClassSig {
    parent: Option<String>,
    span: Span,
}

/// The scope state threaded through a single function (or the top level).
/// Cloneable so a control-flow branch could be checked in isolation if needed;
/// today branches share the parent scope (names leak, Python-style).
struct Ctx {
    /// Names declared so far in this scope (params, then local declarations).
    locals: HashSet<String>,
    in_function: bool,
    loop_depth: usize,
}

impl Checker<'_> {
    fn name_clash(&self, span: Span, message: String) -> Diagnostic {
        self.diag(span, message)
            .with_headline(NAME_TWICE)
            .with_hint("pick a different name")
    }

    fn method_clash(&self, span: Span, message: String) -> Diagnostic {
        self.diag(span, message)
            .with_headline(NAME_TWICE)
            .with_hint("pick a different name for the method")
    }

    /// Validate the inheritance graph: every named parent is a class defined in
    /// this file, and no class is its own ancestor. A parent in another file is not
    /// supported, so it reads here as an unknown parent.
    fn check_inheritance(&self) -> Result<(), Diagnostic> {
        let mut names: Vec<&String> = self.classes.keys().collect();
        names.sort();
        for name in &names {
            let sig = &self.classes[*name];
            if let Some(parent) = &sig.parent {
                if !self.classes.contains_key(parent) {
                    return Err(self
                        .diag(
                            sig.span,
                            format!("{name} inherits from {parent}, which is not a class here"),
                        )
                        .with_headline("very parent. much unknown.")
                        .with_hint(format!(
                            "define many {parent}: in this file, or fix the name"
                        )));
                }
            }
        }
        // A chain that reaches its start again is a loop. A cycle that does not
        // include the start is reported from one of its own members instead.
        let parent_of = |c: &str| self.classes.get(c).and_then(|s| s.parent.as_deref());
        for name in &names {
            let chain: Vec<&str> =
                walk_ancestry(name.as_str(), parent_of, self.classes.len() + 1).collect();
            if let Some(back) = chain.iter().skip(1).position(|c| c == name) {
                let sig = &self.classes[*name];
                return Err(self
                    .diag(
                        sig.span,
                        format!(
                            "these classes inherit in a loop: {}",
                            chain[..back + 2].join(" → ")
                        ),
                    )
                    .with_headline("very loop. much family.")
                    .with_hint("break the cycle — a class cannot be its own ancestor"));
            }
        }
        Ok(())
    }

    /// Is `name` usable at this point? Locals (declared so far) and builtins are
    /// always fine; top-level names are additionally visible inside functions.
    fn in_scope(&self, name: &str, ctx: &Ctx) -> bool {
        crate::builtins::is_builtin(name)
            || ctx.locals.contains(name)
            || (ctx.in_function && self.globals.contains(name))
    }

    fn undeclared_assign(&self, name: &str, span: Span) -> Diagnostic {
        self.diag(
            span,
            format!("cannot assign to {name} before it is declared"),
        )
        .with_headline("very undeclared. much assign.")
        .with_hint(format!("declare it first — such {name} = …"))
    }

    fn diag(&self, span: Span, message: impl Into<String>) -> Diagnostic {
        let source_line = crate::diagnostics::source_line(self.lines, span.line);
        Diagnostic::new(self.path, span.line, span.col, source_line, message)
    }
}
