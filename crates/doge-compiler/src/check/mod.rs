pub(super) use std::collections::{HashMap, HashSet};

pub(super) use crate::ast::{for_each_child_block, Expr, InterpPart, Params, Script, Stmt};
pub(super) use crate::diagnostics::{codes, Code, Diagnostic, Diagnostics};
pub(super) use crate::modules::Program;
pub(super) use crate::token::Span;

use crate::diagnostics::Severity;
use crate::symbols::{walk_ancestry, ProgramIndex};

mod calls;
mod lint;
mod resolve;
mod scopes;
mod session;
mod stmt;
#[cfg(test)]
mod tests;
mod unknown;

use calls::CallSite;
pub use calls::KEYWORD_DYNAMIC_MESSAGE;
use resolve::Resolver;
pub use session::{ClassInfo, FuncInfo, ModuleInfo, SessionScope};

/// Check every file in a program. Each file is first checked in its own scope (a
/// module's functions see only that module's names), and a non-entry module gets
/// the extra "defines things only" rule on top. Then every file's names and calls
/// resolve against one index of the whole program, so a call into another file
/// is checked like a local one. Every error and warning comes back, ordered by
/// file and then position, except the warnings in a file from git
/// ([`crate::ProgramFile::from_git`]).
pub fn check_program(program: &Program) -> Diagnostics {
    let lines: Vec<Vec<String>> = program
        .files
        .iter()
        .map(|file| crate::diagnostics::split_source_lines(&file.source))
        .collect();
    let mut diags = Diagnostics::new();
    for (file, lines) in program.files.iter().zip(&lines) {
        diags.extend(check_scopes(
            &file.path,
            lines,
            &file.script,
            &SessionScope::empty(),
        ));
        if !file.is_entry {
            diags.extend(check_module_defs_only(&file.path, lines, &file.script));
        }
    }
    let index = ProgramIndex::build(program);
    for (file, lines) in program.files.iter().zip(&lines) {
        let resolver = Resolver {
            index: &index,
            file_id: file.file_id,
            path: &file.path,
            source: &file.source,
            lines,
            warnings: Default::default(),
        };
        diags.extend(resolver.file(&file.script));
        diags.extend(lint::file(
            &file.path,
            &file.source,
            lines,
            &file.script,
            true,
        ));
    }
    diags.sort(|path| {
        program
            .files
            .iter()
            .position(|file| file.path == path)
            .unwrap_or(usize::MAX)
    });
    let from_git: Vec<&str> = program
        .files
        .iter()
        .filter(|file| file.from_git)
        .map(|file| file.path.as_str())
        .collect();
    diags.retain(|diag| {
        diag.severity() == Severity::Error || !from_git.contains(&diag.path.as_str())
    });
    diags
}

/// A module file may only *define* things: functions, objects, constants, and
/// imports. A loose statement would have to run at import time, which doge modules
/// never do.
fn check_module_defs_only(path: &str, lines: &[String], script: &Script) -> Vec<Diagnostic> {
    script
        .stmts
        .iter()
        .filter(|stmt| {
            !matches!(
                stmt,
                Stmt::FuncDef { .. }
                    | Stmt::ObjDef { .. }
                    | Stmt::ConstDecl { .. }
                    | Stmt::Import { .. }
            )
        })
        .map(|stmt| {
            Diagnostic::at(
                codes::MODULE_LOOSE_STATEMENT,
                path,
                lines,
                stmt.span(),
                "a module only defines things, but this statement would have to run",
            )
            .with_hint("wrap it in a such …: function, or move it to your main script")
        })
        .collect()
}

/// Run every semantic check over a single `script`. `path`/`source` are only used
/// to render diagnostics against the original text. With no loader, only its
/// stdlib imports name modules; use [`check_program`] for a loaded program.
pub fn check(path: &str, source: &str, script: &Script) -> Diagnostics {
    check_one(path, source, script, &SessionScope::empty(), true)
}

/// Check a REPL snippet against a session's accumulated scope. Identical to
/// [`crate::check()`] but with `session`'s names pre-declared: top-level references to
/// earlier snippets resolve, calls to their functions and objects are checked like
/// any other, and a snippet may redefine a name an earlier one introduced (only
/// the current snippet is checked for duplicate definitions). Constant
/// reassignment and undeclared-name use stay errors. Top-level imports are not
/// warned about as unused: a later snippet may use them.
pub fn check_snippet(
    path: &str,
    source: &str,
    script: &Script,
    session: &SessionScope,
) -> Diagnostics {
    check_one(path, source, script, session, false)
}

/// One file checked on its own against `session`; `imports` warns about unused
/// imports.
fn check_one(
    path: &str,
    source: &str,
    script: &Script,
    session: &SessionScope,
    imports: bool,
) -> Diagnostics {
    let lines = crate::diagnostics::split_source_lines(source);
    let mut diags = Diagnostics::from(check_scopes(path, &lines, script, session));
    let index = session::snippet_index(script, session);
    let resolver = Resolver {
        index: &index,
        file_id: 0,
        path,
        source,
        lines: &lines,
        warnings: Default::default(),
    };
    diags.extend(resolver.file(script));
    diags.extend(lint::file(path, source, &lines, script, imports));
    diags.sort(|_| 0);
    diags
}

/// The scope checks over one file: names declared before use, unique
/// definitions, constants, control flow, and the inheritance graph.
fn check_scopes(
    path: &str,
    lines: &[String],
    script: &Script,
    session: &SessionScope,
) -> Vec<Diagnostic> {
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
                        span: Span::default(),
                    },
                )
            })
            .collect(),
        declared: unknown::declarations(script),
        diags: Vec::new(),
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

    checker.check_unique_toplevel(script);
    checker.check_inheritance();

    let mut ctx = Ctx {
        // Prior-session names are in scope at the top level from the first line;
        // this snippet's own names are added by `check_stmt` as it reaches them,
        // preserving declare-before-use *within* the snippet.
        locals: session.globals.iter().cloned().collect(),
        in_function: false,
        loop_depth: 0,
        owners: Vec::new(),
    };
    checker.check_stmts(&script.stmts, &mut ctx);
    checker.diags
}

struct Checker<'a> {
    path: &'a str,
    lines: &'a [String],
    /// All top-level names, visible from inside any function body.
    globals: HashSet<String>,
    /// Names bound with `so … =`; reassigning any of them is an error.
    consts: HashSet<String>,
    /// Object definitions in this file, by name, with their parent, for validating
    /// the inheritance graph.
    classes: HashMap<String, ClassSig>,
    /// Every name this file binds anywhere, for explaining an unknown one.
    declared: unknown::Declarations,
    diags: Vec<Diagnostic>,
}

struct ClassSig {
    parent: Option<String>,
    span: Span,
}

/// The scope state threaded through a single function (or the top level).
/// Branches share it, so a name bound in a block stays visible after it.
struct Ctx {
    /// Names declared so far in this scope (params, then local declarations).
    locals: HashSet<String>,
    in_function: bool,
    loop_depth: usize,
    /// The functions enclosing this point, outermost first, by their spans.
    owners: Vec<Span>,
}

impl Checker<'_> {
    /// A name defined twice; `first`, when known, is where it was defined first.
    fn name_clash(&self, span: Span, message: String, first: Option<Span>) -> Diagnostic {
        self.clash(span, message, first)
            .with_hint("pick a different name")
    }

    fn method_clash(&self, span: Span, message: String, first: Span) -> Diagnostic {
        self.clash(span, message, Some(first))
            .with_hint("pick a different name for the method")
    }

    fn clash(&self, span: Span, message: String, first: Option<Span>) -> Diagnostic {
        let diag = self.diag(codes::DUPLICATE_NAME, span, message);
        match first {
            Some(first) => diag.with_label(self.lines, first, "first defined here"),
            None => diag,
        }
    }

    /// Validate the inheritance graph: every named parent is a class defined in
    /// this file, and no class is its own ancestor. A parent in another file is not
    /// supported, so it reads here as an unknown parent.
    fn check_inheritance(&mut self) {
        let mut names: Vec<&String> = self.classes.keys().collect();
        names.sort();
        let mut found = Vec::new();
        for name in &names {
            let sig = &self.classes[*name];
            if let Some(parent) = &sig.parent {
                if !self.classes.contains_key(parent) {
                    let candidates = self.classes.keys().map(String::as_str);
                    let diag = self.diag(
                        codes::PARENT_UNKNOWN,
                        sig.span,
                        format!("{name} inherits from {parent}, which is not a class here"),
                    );
                    found.push(match crate::diagnostics::best_match(parent, candidates) {
                        Some(close) => diag.with_hint(format!("did you mean {close}?")),
                        None => diag.with_hint(format!(
                            "define many {parent}: in this file, or fix the name"
                        )),
                    });
                }
            }
        }
        // A chain that reaches its start again is a loop. A cycle that does not
        // include the start is reported from one of its own members instead.
        let parent_of = |c: &str| self.classes.get(c).and_then(|s| s.parent.as_deref());
        let mut in_reported_cycle: HashSet<&str> = HashSet::new();
        for name in &names {
            if in_reported_cycle.contains(name.as_str()) {
                continue;
            }
            let chain: Vec<&str> =
                walk_ancestry(name.as_str(), parent_of, self.classes.len() + 1).collect();
            if let Some(back) = chain.iter().skip(1).position(|c| c == name) {
                in_reported_cycle.extend(&chain[..back + 1]);
                let sig = &self.classes[*name];
                found.push(
                    self.diag(
                        codes::INHERITANCE_CYCLE,
                        sig.span,
                        format!(
                            "these classes inherit in a loop: {}",
                            chain[..back + 2].join(" → ")
                        ),
                    )
                    .with_hint("break the cycle: a class cannot be its own ancestor"),
                );
            }
        }
        self.diags.extend(found);
    }

    /// Keep a check's error, if it found one.
    fn report(&mut self, result: Result<(), Diagnostic>) {
        if let Err(diag) = result {
            self.diags.push(diag);
        }
    }

    /// Is `name` usable at this point? Locals (declared so far) and builtins are
    /// always fine; top-level names are additionally visible inside functions.
    fn in_scope(&self, name: &str, ctx: &Ctx) -> bool {
        crate::builtins::is_builtin(name)
            || ctx.locals.contains(name)
            || (ctx.in_function && self.globals.contains(name))
    }

    fn undeclared_assign(&self, name: &str, span: Span, ctx: &Ctx) -> Diagnostic {
        let diag = self.diag(
            codes::UNDECLARED_ASSIGN,
            span,
            format!("cannot assign to {name} before it is declared"),
        );
        self.explain_unknown(diag, name, span, ctx)
    }

    fn diag(&self, code: Code, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::at(code, self.path, self.lines, span, message)
    }
}
