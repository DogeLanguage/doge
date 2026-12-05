//! The names in scope at the cursor: the binding rules of the resolver's
//! scopes, read off the AST (or, mid-edit, a token scan).

use std::collections::HashSet;

use super::CompletionKind;
use crate::ast::{child_exprs, comprehension_names, for_each_stmt_expr, Expr, Params, Stmt};
use crate::token::{Span, TokenKind};

/// The names visible at (`line`, `col`). Uses the parsed AST when the buffer
/// parses; otherwise falls back to a token scan of declared names.
pub(super) fn in_scope_names(
    path: &str,
    source: &str,
    line: u32,
    col: u32,
) -> Vec<(String, CompletionKind)> {
    match crate::parser::parse(path, source) {
        Ok(script) => {
            let mut callables = HashSet::new();
            collect_callables(&script.stmts, &mut callables);
            let mut names = Vec::new();
            scope_names_at(&script.stmts, line, col, &mut names);
            names
                .into_iter()
                .map(|name| {
                    let kind = if callables.contains(&name) {
                        CompletionKind::Function
                    } else {
                        CompletionKind::Variable
                    };
                    (name, kind)
                })
                .collect()
        }
        Err(_) => lexical_names(path, source)
            .into_iter()
            .map(|name| (name, CompletionKind::Variable))
            .collect(),
    }
}

fn at_or_after(start: Span, line: u32, col: u32) -> bool {
    line > start.line || (line == start.line && col >= start.col)
}

/// True when the cursor at (`line`, `col`) falls in `[start, end)`; `end` is the
/// next sibling's start, or `None` at the end of the block.
fn within(start: Span, end: Option<Span>, line: u32, col: u32) -> bool {
    if !at_or_after(start, line, col) {
        return false;
    }
    match end {
        None => true,
        Some(end) => line < end.line || (line == end.line && col < end.col),
    }
}

/// Collect the names visible at the cursor, as the resolver scopes them: what
/// this block binds (its loops' variables and caught errors' names aside), plus
/// the names of the innermost construct the cursor sits inside: parameters, a
/// loop's variables in its body, a caught error's name in its handler.
fn scope_names_at(stmts: &[Stmt], line: u32, col: u32, out: &mut Vec<String>) {
    let mut bound: Vec<String> = crate::resolve::plain_names(stmts).into_iter().collect();
    bound.sort();
    for name in bound {
        push_unique(out, name);
    }
    for (i, stmt) in stmts.iter().enumerate() {
        let end = stmts.get(i + 1).map(|next| next.span());
        if !within(stmt.span(), end, line, col) {
            continue;
        }
        for_each_stmt_expr(stmt, &mut |expr| expr_scope_names(expr, line, col, out));
        match stmt {
            Stmt::FuncDef { params, body, .. } => {
                push_params(params, out);
                scope_names_at(body, line, col, out);
            }
            Stmt::ObjDef { methods, .. } => scope_names_at(methods, line, col, out),
            Stmt::For {
                vars, rest, body, ..
            } => {
                if body
                    .first()
                    .is_some_and(|first| at_or_after(first.span(), line, col))
                {
                    for var in vars.iter().chain(rest) {
                        push_unique(out, var.clone());
                    }
                }
                scope_names_at(body, line, col, out);
            }
            Stmt::While { body, .. } => scope_names_at(body, line, col, out),
            Stmt::If {
                branches,
                else_body,
                ..
            } => {
                for (_, body) in branches {
                    scope_names_at(body, line, col, out);
                }
                if let Some(body) = else_body {
                    scope_names_at(body, line, col, out);
                }
            }
            Stmt::Try {
                body,
                catch,
                cleanup,
                ..
            } => {
                scope_names_at(body, line, col, out);
                if let Some(catch) = catch {
                    let in_cleanup = cleanup
                        .as_ref()
                        .and_then(|cleanup| cleanup.first())
                        .is_some_and(|first| at_or_after(first.span(), line, col));
                    if let (Some(name), false) = (&catch.name, in_cleanup) {
                        if at_or_after(catch.span, line, col) {
                            push_unique(out, name.clone());
                        }
                    }
                    scope_names_at(&catch.body, line, col, out);
                }
                if let Some(cleanup) = cleanup {
                    scope_names_at(cleanup, line, col, out);
                }
            }
            _ => {}
        }
        break;
    }
}

/// The names the lambdas and comprehensions around the cursor bind.
fn expr_scope_names(expr: &Expr, line: u32, col: u32, out: &mut Vec<String>) {
    let span = expr.span();
    let after_end = line > span.end_line || (line == span.end_line && col > span.end_col);
    if !at_or_after(span, line, col) || after_end {
        return;
    }
    match expr {
        Expr::Lambda { params, .. } => push_params(params, out),
        Expr::Comprehension { clauses, .. } => {
            for name in comprehension_names(clauses) {
                push_unique(out, name);
            }
        }
        _ => {}
    }
    for child in child_exprs(expr) {
        expr_scope_names(child, line, col, out);
    }
}

fn push_params(params: &Params, out: &mut Vec<String>) {
    for name in params.binding_names() {
        push_unique(out, name);
    }
}

fn push_unique(out: &mut Vec<String>, name: String) {
    if !out.contains(&name) {
        out.push(name);
    }
}

/// Every function and object name declared anywhere, nested bodies included.
/// Used only to tag a completion as a function rather than a plain variable.
fn collect_callables(stmts: &[Stmt], out: &mut HashSet<String>) {
    for stmt in stmts {
        match stmt {
            Stmt::FuncDef { name, body, .. } => {
                out.insert(name.clone());
                collect_callables(body, out);
            }
            Stmt::ObjDef { name, methods, .. } => {
                out.insert(name.clone());
                collect_callables(methods, out);
            }
            other => {
                crate::ast::for_each_child_block(other, &mut |block| collect_callables(block, out))
            }
        }
    }
}

/// Best-effort declared names from the token stream, for when the buffer does not
/// parse. Recognises the leading token of each binding form (`such`/`so name`,
/// `many Name`, `much` params, `for` vars, `oh no err!`). Flat, with no scoping,
/// but enough to keep completion useful mid-edit.
fn lexical_names(path: &str, source: &str) -> Vec<String> {
    let tokens = crate::lexer::lex(path, source).tokens;
    let mut out = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match &token.kind {
            TokenKind::Such | TokenKind::So | TokenKind::Many | TokenKind::Aka => {
                if let Some(TokenKind::Ident(name)) = tokens.get(i + 1).map(|t| &t.kind) {
                    push_unique(&mut out, name.clone());
                }
            }
            TokenKind::Much | TokenKind::For => {
                for next in &tokens[i + 1..] {
                    match &next.kind {
                        TokenKind::Ident(name) => push_unique(&mut out, name.clone()),
                        TokenKind::Colon | TokenKind::Newline | TokenKind::In => break,
                        _ => {}
                    }
                }
            }
            TokenKind::OhNo => {
                if let Some(TokenKind::Ident(name)) = tokens.get(i + 1).map(|t| &t.kind) {
                    push_unique(&mut out, name.clone());
                }
            }
            _ => {}
        }
    }
    out
}
