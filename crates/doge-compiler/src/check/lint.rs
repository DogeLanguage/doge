//! Warnings: code after a `return`/`bork`/`continue`/`bonk` that can never run,
//! an import nothing uses, and a local variable nothing reads. Each is certain:
//! a name read anywhere it could be seen counts as used, so no warning is a
//! guess.

use super::scopes::stmt_bindings;
use super::*;
use crate::ast::{collect_reads, collect_used, free_names};

/// Every warning in one file. `imports` is false for a REPL snippet, whose
/// imports later snippets may use.
pub(super) fn file(
    path: &str,
    source: &str,
    lines: &[String],
    script: &Script,
    imports: bool,
) -> Vec<Diagnostic> {
    let mut lint = Lint {
        path,
        source,
        lines,
        found: Vec::new(),
    };
    lint.unreachable(&script.stmts);
    if imports {
        lint.unused_imports(&script.stmts);
    }
    lint.functions(&script.stmts);
    lint.found
}

struct Lint<'a> {
    path: &'a str,
    source: &'a str,
    lines: &'a [String],
    found: Vec<Diagnostic>,
}

impl Lint<'_> {
    /// In each block, the first statement after one that always leaves it. A
    /// function or object definition there still counts, since doge hoists it.
    fn unreachable(&mut self, stmts: &[Stmt]) {
        if let Some(exit) = stmts.iter().position(leaves_block) {
            let dead = stmts[exit + 1..].iter().find(|stmt| {
                !matches!(
                    stmt,
                    Stmt::FuncDef { .. } | Stmt::ObjDef { .. } | Stmt::Import { .. }
                )
            });
            if let Some(dead) = dead {
                let exit = &stmts[exit];
                let label = match exit {
                    Stmt::If { .. } | Stmt::Try { .. } => "every way through this leaves the block",
                    _ => "the block always leaves here",
                };
                let diag = self
                    .diag(
                        codes::UNREACHABLE_CODE,
                        self.to_line_end(dead.span()),
                        "this code never runs",
                    )
                    .with_label(self.lines, exit.span(), label)
                    .with_hint("remove it, or move it above the line that leaves the block");
                self.found.push(diag);
            }
        }
        for stmt in stmts {
            for_each_child_block(stmt, &mut |block| self.unreachable(block));
            for body in function_bodies(stmt) {
                self.unreachable(body);
            }
        }
    }

    fn unused_imports(&mut self, stmts: &[Stmt]) {
        let mut used = HashSet::new();
        collect_used(stmts, &mut used);
        for stmt in stmts {
            if let Stmt::ObjDef { methods, .. } = stmt {
                for method in methods.iter().filter_map(crate::ast::FuncDefRef::of) {
                    used.extend(free_names(&method.params.binding_names(), method.body));
                }
            }
        }
        for stmt in stmts {
            if let Stmt::Import { module, span, .. } = stmt {
                if !used.contains(module) {
                    let diag = self
                        .diag(
                            codes::UNUSED_IMPORT,
                            *span,
                            format!("{module} is imported but never used"),
                        )
                        .with_suggestion(
                            self.lines,
                            self.whole_line(*span),
                            "",
                            format!("remove the line so {module}"),
                        );
                    self.found.push(diag);
                }
            }
        }
    }

    /// The unused locals of every function and method, at any depth.
    fn functions(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            match stmt {
                Stmt::FuncDef { body, .. } => {
                    self.unused_locals(body);
                    self.functions(body);
                }
                Stmt::ObjDef { methods, .. } => self.functions(methods),
                _ => for_each_child_block(stmt, &mut |block| self.functions(block)),
            }
        }
    }

    /// The variables one function body binds that it never reads. Parameters and
    /// `oh no` error names are left out (the syntax requires them: a callback's
    /// arity is fixed, and a handler always names its error), and so is a name
    /// starting with `_`.
    fn unused_locals(&mut self, body: &[Stmt]) {
        let mut read = HashSet::new();
        collect_reads(body, &mut read);
        let mut used = HashSet::new();
        collect_used(body, &mut used);
        let mut bindings: Vec<(&str, Span)> = Vec::new();
        collect_bindings(body, &mut bindings);
        let mut reported = HashSet::new();
        for (name, span) in bindings {
            if name.starts_with('_') || read.contains(name) || !reported.insert(name) {
                continue;
            }
            let diag = if used.contains(name) {
                self.diag(
                    codes::UNUSED_VARIABLE,
                    span,
                    format!("{name} is assigned but never read"),
                )
                .with_hint(format!("read it, or remove {name} and its assignments"))
            } else {
                self.diag(
                    codes::UNUSED_VARIABLE,
                    span,
                    format!("{name} is never used"),
                )
                .with_suggestion(
                    self.lines,
                    span,
                    format!("_{name}"),
                    format!("use it, or name it _{name} to show it is unused"),
                )
            };
            self.found.push(diag);
        }
    }

    /// `span` stretched to the end of its line's content.
    fn to_line_end(&self, span: Span) -> Span {
        let Some(line) = self.lines.get((span.line as usize).saturating_sub(1)) else {
            return span;
        };
        let content = line.trim_end();
        let from = (span.col as usize).saturating_sub(1);
        let rest: String = content.chars().skip(from).collect();
        Span::on_line(
            span.line,
            span.col as usize,
            span.start as usize,
            rest.chars().count(),
            rest.len(),
        )
    }

    /// The line `span` starts on, through its line break, so deleting it leaves
    /// no blank line behind.
    fn whole_line(&self, span: Span) -> Span {
        let before = self.source.get(..span.start as usize).unwrap_or_default();
        let start = before.rfind('\n').map_or(0, |newline| newline + 1);
        let line = self.source.get(start..).unwrap_or_default();
        let end = match line.find('\n') {
            Some(newline) => Span::on_line(span.line + 1, 1, start + newline + 1, 0, 0),
            None => Span::on_line(span.line, 1, start, line.chars().count(), line.len()),
        };
        Span::on_line(span.line, 1, start, 0, 0).to(end)
    }

    fn diag(&self, code: Code, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::at(code, self.path, self.lines, span, message)
    }
}

/// Whether running `stmt` never falls through to the next statement: a
/// `return`, `bork`, `continue`, or `bonk`, an `if` whose every branch (with an
/// `else`) leaves, or a `pls` whose body and handler both leave.
fn leaves_block(stmt: &Stmt) -> bool {
    let block_leaves = |block: &[Stmt]| block.iter().any(leaves_block);
    match stmt {
        Stmt::Return { .. } | Stmt::Bork { .. } | Stmt::Continue { .. } | Stmt::Bonk { .. } => true,
        Stmt::If {
            branches,
            else_body: Some(else_body),
            ..
        } => branches.iter().all(|(_, body)| block_leaves(body)) && block_leaves(else_body),
        Stmt::Try { body, handler, .. } => block_leaves(body) && block_leaves(handler),
        _ => false,
    }
}

/// The bodies of the functions a statement defines: its own, or an object's
/// methods'.
fn function_bodies(stmt: &Stmt) -> Vec<&[Stmt]> {
    match stmt {
        Stmt::FuncDef { body, .. } => vec![body],
        Stmt::ObjDef { methods, .. } => methods.iter().flat_map(function_bodies).collect(),
        _ => Vec::new(),
    }
}

/// The variable bindings of one function body other than `oh no` error names,
/// crossing blocks but not nested functions, in source order.
fn collect_bindings<'a>(body: &'a [Stmt], out: &mut Vec<(&'a str, Span)>) {
    for stmt in body {
        if !matches!(stmt, Stmt::Try { .. }) {
            out.extend(stmt_bindings(stmt));
        }
        for_each_child_block(stmt, &mut |block| collect_bindings(block, out));
    }
}
