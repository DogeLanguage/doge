pub(super) use std::collections::{HashMap, HashSet};

pub(super) use crate::ast::{
    for_each_child_block, CompClause, Expr, InterpPart, Params, Parent, Script, Stmt,
};
pub(super) use crate::diagnostics::{codes, Code, Diagnostic, Diagnostics};
pub(super) use crate::modules::Program;
pub(super) use crate::token::Span;

use crate::diagnostics::Severity;
use crate::resolve::{resolve_in_session, FileNames, Unknown};
use crate::session::{self, SessionScope};
pub(super) use crate::symbols::{walk_ancestry, ProgramIndex, BUILTIN_CLASSES};

mod bind;
mod calls;
mod classes;
mod errors;
mod flow;
mod lint;
mod members;
mod resolve;
mod scopes;
mod stmt;
#[cfg(test)]
mod tests;
mod unknown;

use calls::CallSite;
use resolve::Resolver;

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
            (&file.script, &file.names),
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
            (&file.script, &file.names),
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
    let index = session::snippet_index(script, session);
    let mut script = script.clone();
    let names = resolve_in_session(&mut script, &index, session);
    let mut diags = Diagnostics::from(check_scopes(path, &lines, (&script, &names), session));
    let resolver = Resolver {
        index: &index,
        file_id: 0,
        path,
        source,
        lines: &lines,
        warnings: Default::default(),
    };
    diags.extend(resolver.file(&script));
    diags.extend(lint::file(path, source, &lines, (&script, &names), imports));
    diags.sort(|_| 0);
    diags
}

/// The scope checks over one file: names declared before use (as the resolver
/// found them), unique definitions, control flow, the inheritance graph, and
/// definite assignment, redeclaration, and constants ([`flow`]).
fn check_scopes(
    path: &str,
    lines: &[String],
    (script, names): (&Script, &FileNames),
    session: &SessionScope,
) -> Vec<Diagnostic> {
    let mut checker = Checker {
        path,
        lines,
        names,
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
        diags: Vec::new(),
    };
    for (id, name) in BUILTIN_CLASSES.into_iter().enumerate() {
        let parent = (id > 0).then(|| Parent::named(BUILTIN_CLASSES[0]));
        let span = Span::default();
        checker
            .classes
            .insert(name.to_string(), ClassSig { parent, span });
    }
    for stmt in &script.stmts {
        if let Stmt::ObjDef {
            name, parent, span, ..
        } = stmt
        {
            checker.classes.insert(
                name.clone(),
                ClassSig {
                    parent: parent.clone(),
                    span: *span,
                },
            );
        }
    }

    checker.check_unique_toplevel(script);
    checker.check_inheritance();
    let mut ctx = Ctx {
        in_function: false,
        loop_depth: 0,
        cleanup_depth: None,
    };
    checker.check_stmts(&script.stmts, &mut ctx);
    let session_names: Vec<String> = session
        .globals
        .iter()
        .chain(&session.global_slots)
        .cloned()
        .collect();
    let flowed = flow::file(&checker, script, (&session_names, &session.consts));
    checker.diags.extend(flowed);
    checker.diags
}

struct Checker<'a> {
    path: &'a str,
    lines: &'a [String],
    /// What resolving the file found: the names it does not know.
    names: &'a FileNames,
    /// Object definitions in this file, by name, with their parent, for validating
    /// the inheritance graph.
    classes: HashMap<String, ClassSig>,
    diags: Vec<Diagnostic>,
}

struct ClassSig {
    parent: Option<Parent>,
    span: Span,
}

/// Where in a function (or the top level) the check is.
struct Ctx {
    in_function: bool,
    loop_depth: usize,
    /// Inside an `anyway` block: the `loop_depth` it started at.
    cleanup_depth: Option<usize>,
}

impl Ctx {
    /// Whether a `bork` or `continue` here would jump out of an `anyway` block:
    /// no loop starts inside the block, but one is around it.
    fn leaves_cleanup(&self) -> bool {
        self.loop_depth > 0 && self.cleanup_depth == Some(self.loop_depth)
    }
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

    /// Validate the inheritance graph: every parent named without a module is a
    /// class defined in this file (or a built-in one), and no class is its own
    /// ancestor. A `module.Class` parent is checked against the module's classes
    /// ([`resolve::Resolver`]), and ends a chain here: no module reaches back.
    fn check_inheritance(&mut self) {
        let mut names: Vec<&String> = self.classes.keys().collect();
        names.sort();
        let mut found = Vec::new();
        for name in &names {
            let sig = &self.classes[*name];
            if let Some(Parent {
                module: None,
                name: parent,
                span: at,
            }) = &sig.parent
            {
                let defined_here = sig.span != Span::default();
                let shadowing = self.names.declarations.iter().find(|d| {
                    defined_here
                        && d.name == *parent
                        && d.owner.is_none()
                        && d.scoped.is_none()
                        && self
                            .classes
                            .get(parent)
                            .is_some_and(|class| class.span != d.span)
                });
                if let Some(shadowing) = shadowing {
                    let diag = self
                        .diag(
                            codes::PARENT_UNKNOWN,
                            *at,
                            format!("{name} inherits from {parent}, which is not a class here"),
                        )
                        .with_label(
                            self.lines,
                            shadowing.span,
                            format!("this {parent} shadows the built-in class {parent}"),
                        )
                        .with_hint(format!(
                            "rename it to keep inheriting from the built-in class {parent}"
                        ));
                    found.push(diag);
                }
                if !self.classes.contains_key(parent) {
                    let candidates = self.classes.keys().map(String::as_str);
                    let diag = self.diag(
                        codes::PARENT_UNKNOWN,
                        *at,
                        format!("{name} inherits from {parent}, which is not a class here"),
                    );
                    found.push(match crate::diagnostics::best_match(parent, candidates) {
                        Some(close) => diag.with_suggestion(
                            self.lines,
                            *at,
                            close,
                            format!("did you mean {close}?"),
                        ),
                        None => diag.with_hint(format!(
                            "define many {parent}: in this file, or fix the name"
                        )),
                    });
                }
            }
        }
        // A chain that reaches its start again is a loop. A cycle that does not
        // include the start is reported from one of its own members instead.
        let parent_of = |c: &str| {
            let parent = self.classes.get(c)?.parent.as_ref()?;
            parent.module.is_none().then_some(parent.name.as_str())
        };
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

    /// The resolver's finding when `span`, a name, is not declared where it is.
    fn unknown_at(&self, span: Span) -> Option<&Unknown> {
        self.names.unknown.get(&span.start)
    }

    fn undeclared_assign(&self, name: &str, span: Span, unknown: &Unknown) -> Diagnostic {
        let diag = self.diag(
            codes::UNDECLARED_ASSIGN,
            span,
            format!("cannot assign to {name} before it is declared"),
        );
        self.explain_unknown(diag, name, span, unknown)
    }

    fn diag(&self, code: Code, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::at(code, self.path, self.lines, span, message)
    }
}
