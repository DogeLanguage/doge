//! Candidates come from the same tables the checker and codegen use
//! ([`KEYWORDS`], [`BUILTINS`], [`MODULES`]) plus in-scope names from the AST, so
//! completion never drifts from what the compiler accepts.
//!
//! A mid-edit buffer often does not parse; then a best-effort token scan still
//! surfaces declared names. That scan is a fallback, not a second definition of
//! the binding rules, which live in [`hoisted_names`]/[`crate::ast::child_funcdefs`].

use std::collections::{HashMap, HashSet};

use crate::ast::{
    child_exprs, comprehension_names, for_each_stmt_expr, hoisted_names, Expr, Params, Stmt,
};
use crate::builtins::BUILTINS;
use crate::keywords::KEYWORDS;
use crate::stdlib::{self, MODULES};
use crate::token::{Span, TokenKind};

/// One completion candidate: the text to insert and what kind of thing it is
/// (so the editor can show the right icon).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    pub kind: CompletionKind,
    /// A deprecated module member, which editors strike through.
    pub deprecated: bool,
}

/// The category of a [`Completion`], mapped to an editor icon by the language
/// server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Keyword,
    Builtin,
    Variable,
    Function,
    Module,
    Member,
}

/// The completion candidates offered at 1-based (`line`, `col`) in `source`
/// (named `path` for lexing).
pub fn complete(path: &str, source: &str, line: u32, col: u32) -> Vec<Completion> {
    match cursor_context(source, line, col) {
        Context::Member(base) => member_completions(path, source, &base),
        Context::Import => module_name_completions(),
        Context::General => general_completions(path, source, line, col),
    }
}

/// What the text just before the cursor tells us to complete.
enum Context {
    /// `base.<partial>`: the members of `base`.
    Member(String),
    /// Just after `so `: a module name.
    Import,
    /// Anything else: keywords, builtins, and in-scope names.
    General,
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Read the current line up to the cursor and classify what is being typed.
fn cursor_context(source: &str, line: u32, col: u32) -> Context {
    let line_text = source
        .split('\n')
        .nth((line as usize).saturating_sub(1))
        .unwrap_or("");
    let chars: Vec<char> = line_text.chars().collect();
    let caret = (col.saturating_sub(1) as usize).min(chars.len());
    let prefix = &chars[..caret];

    let mut word = caret;
    while word > 0 && is_ident_char(prefix[word - 1]) {
        word -= 1;
    }

    // `base.<partial>`: a dot directly before the partial word, an identifier
    // directly before the dot (member access has no spaces).
    if word > 0 && prefix[word - 1] == '.' {
        let dot = word - 1;
        let mut start = dot;
        while start > 0 && is_ident_char(prefix[start - 1]) {
            start -= 1;
        }
        let base: String = prefix[start..dot].iter().collect();
        if !base.is_empty() {
            return Context::Member(base);
        }
    }

    // `so <partial>`: the word before the cursor (across spaces) is `so`.
    let mut before = word;
    while before > 0 && prefix[before - 1].is_whitespace() {
        before -= 1;
    }
    let mut prev_start = before;
    while prev_start > 0 && is_ident_char(prefix[prev_start - 1]) {
        prev_start -= 1;
    }
    if prefix[prev_start..before].iter().collect::<String>() == "so" {
        return Context::Import;
    }

    Context::General
}

/// The members of `base`, but only when `base` names a stdlib module the buffer
/// has imported. An unknown base (e.g. an object variable) yields nothing rather
/// than misleading suggestions.
fn member_completions(path: &str, source: &str, base: &str) -> Vec<Completion> {
    let imports = imported_modules(path, source);
    let Some(module) = imports.get(base).and_then(|name| stdlib::module(name)) else {
        return class_const_completions(path, source, base);
    };
    let mut out = Vec::new();
    for func in module.funcs {
        out.push(Completion {
            label: func.name.to_string(),
            kind: CompletionKind::Member,
            deprecated: func.successor.is_some(),
        });
    }
    for (name, _) in module.consts {
        out.push(Completion {
            label: name.to_string(),
            kind: CompletionKind::Member,
            deprecated: false,
        });
    }
    out
}

/// The constants of the class `base` names in the buffer, its parents' (in
/// the buffer) included.
fn class_const_completions(path: &str, source: &str, base: &str) -> Vec<Completion> {
    let (script, _) = crate::parser::parse_recovering(path, source);
    let class_named = |name: &str| {
        script.stmts.iter().find_map(|stmt| match stmt {
            Stmt::ObjDef {
                name: own,
                parent,
                consts,
                ..
            } if own == name => Some((parent, consts)),
            _ => None,
        })
    };
    let mut out: Vec<Completion> = Vec::new();
    let mut next = Some(base.to_string());
    let mut seen = HashSet::new();
    while let Some((parent, consts)) = next.take().and_then(|name| class_named(&name)) {
        for name in crate::symbols::const_names(consts) {
            if seen.insert(name.to_string()) {
                out.push(Completion {
                    label: name.to_string(),
                    kind: CompletionKind::Member,
                    deprecated: false,
                });
            }
        }
        next = parent
            .as_ref()
            .filter(|parent| parent.module.is_none() && seen.insert(format!("{parent}.")))
            .map(|parent| parent.name.clone());
    }
    out
}

fn module_name_completions() -> Vec<Completion> {
    MODULES
        .iter()
        .map(|m| Completion {
            label: m.name.to_string(),
            kind: CompletionKind::Module,
            deprecated: false,
        })
        .collect()
}

/// Keywords, builtins, imported modules, and the names in scope at the cursor.
fn general_completions(path: &str, source: &str, line: u32, col: u32) -> Vec<Completion> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |out: &mut Vec<Completion>, label: String, kind: CompletionKind| {
        if seen.insert(label.clone()) {
            out.push(Completion {
                label,
                kind,
                deprecated: false,
            });
        }
    };

    for (spelling, kind) in KEYWORDS {
        // `def`/`class` are reserved only to answer with a hint; they are not
        // Doge keywords, so never offer them.
        if matches!(kind, TokenKind::Def | TokenKind::Class) {
            continue;
        }
        push(&mut out, spelling.to_string(), CompletionKind::Keyword);
    }
    for builtin in BUILTINS {
        push(&mut out, builtin.name.to_string(), CompletionKind::Builtin);
    }
    for class in crate::symbols::BUILTIN_CLASSES {
        push(&mut out, class.to_string(), CompletionKind::Builtin);
    }
    let mut modules: Vec<String> = imported_modules(path, source).into_keys().collect();
    modules.sort();
    for module in modules {
        push(&mut out, module, CompletionKind::Module);
    }
    for (name, kind) in in_scope_names(path, source, line, col) {
        push(&mut out, name, kind);
    }
    out
}

/// The names visible at (`line`, `col`). Uses the parsed AST when the buffer
/// parses; otherwise falls back to a token scan of declared names.
fn in_scope_names(path: &str, source: &str, line: u32, col: u32) -> Vec<(String, CompletionKind)> {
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

/// Collect the names visible at the cursor: this block's hoisted names, plus the
/// scope-introduced names (params, loop vars, error name) of the innermost
/// construct the cursor sits inside. Over-inclusion is preferred to omission:
/// suggesting a slightly out-of-scope name is a smaller harm than hiding a valid
/// one, and the checker still flags a genuine misuse.
fn scope_names_at(stmts: &[Stmt], line: u32, col: u32, out: &mut Vec<String>) {
    for name in hoisted_names(stmts) {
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
                for var in vars {
                    push_unique(out, var.clone());
                }
                if let Some(rest) = rest {
                    push_unique(out, rest.clone());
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
                    if let Some(name) = &catch.name {
                        push_unique(out, name.clone());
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

/// The modules the buffer imports, by the name each binds (`so nerd aka n` binds
/// `n` to `nerd`), from the AST when it parses, else from a token scan.
fn imported_modules(path: &str, source: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    match crate::parser::parse(path, source) {
        Ok(script) => collect_imports(&script.stmts, &mut out),
        Err(_) => out.extend(lexical_imports(path, source)),
    }
    out
}

fn collect_imports(stmts: &[Stmt], out: &mut HashMap<String, String>) {
    for stmt in stmts {
        if let Stmt::Import { module, alias, .. } = stmt {
            let named = crate::ast::imported_name(module, alias.as_ref());
            out.insert(module.clone(), named.to_string());
        }
        crate::ast::for_each_child_block(stmt, &mut |block| collect_imports(block, out));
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

fn lexical_imports(path: &str, source: &str) -> Vec<(String, String)> {
    let tokens = crate::lexer::lex(path, source).tokens;
    let kinds: Vec<&TokenKind> = tokens.iter().map(|t| &t.kind).collect();
    let mut out = Vec::new();
    for at in 0..kinds.len() {
        if let [TokenKind::So, TokenKind::Ident(name), rest @ ..] = &kinds[at..] {
            let bound = match rest {
                [TokenKind::Aka, TokenKind::Ident(alias), ..] => alias,
                _ => name,
            };
            out.push((bound.clone(), name.clone()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(source: &str, line: u32, col: u32) -> Vec<String> {
        complete("buf.doge", source, line, col)
            .into_iter()
            .map(|c| c.label)
            .collect()
    }

    fn completion(source: &str, line: u32, col: u32, label: &str) -> Option<Completion> {
        complete("buf.doge", source, line, col)
            .into_iter()
            .find(|c| c.label == label)
    }

    #[test]
    fn general_offers_keywords_and_builtins() {
        let got = labels("bark \n", 1, 6);
        assert!(got.contains(&"such".to_string()));
        assert!(got.contains(&"if".to_string()));
        assert!(got.contains(&"len".to_string()));
        assert!(got.contains(&"range".to_string()));
    }

    #[test]
    fn reserved_words_are_never_offered() {
        let got = labels("\n", 1, 1);
        assert!(!got.contains(&"def".to_string()));
        assert!(!got.contains(&"class".to_string()));
    }

    #[test]
    fn top_level_names_are_in_scope() {
        // `greet`'s own `wow` closes the function; the trailing `wow` ends the
        // script. The cursor sits on the blank line between them.
        let src = "such greeting = \"hi\"\nsuch greet much name:\n  bark name\nwow\n\nwow\n";
        let got = labels(src, 5, 1);
        assert!(got.contains(&"greeting".to_string()));
        assert!(got.contains(&"greet".to_string()));
        assert_eq!(
            completion(src, 5, 1, "greet").map(|c| c.kind),
            Some(CompletionKind::Function)
        );
        assert_eq!(
            completion(src, 5, 1, "greeting").map(|c| c.kind),
            Some(CompletionKind::Variable)
        );
    }

    #[test]
    fn lambda_params_and_comprehension_names_are_visible_only_inside_them() {
        let src = "such f = much dog: dog + 1\nsuch xs = [pup * 2 for pup in [1]]\nwow\n";
        assert!(labels(src, 1, 24).contains(&"dog".to_string()));
        assert!(labels(src, 2, 13).contains(&"pup".to_string()));
        let outside = labels(src, 3, 1);
        assert!(!outside.contains(&"dog".to_string()));
        assert!(!outside.contains(&"pup".to_string()));
    }

    #[test]
    fn a_param_is_visible_only_inside_its_function() {
        let src = "such greet much name:\n  bark name\nwow\nwow\n";
        assert!(labels(src, 2, 3).contains(&"name".to_string()));
        let src_after = "such greet much name:\n  bark name\nwow\nsuch other = 1\nwow\n";
        let after = labels(src_after, 4, 1);
        assert!(!after.contains(&"name".to_string()));
        assert!(after.contains(&"other".to_string()));
    }

    #[test]
    fn a_deprecated_member_is_flagged() {
        let got = complete("t.doge", "so strings\nbark strings.\n", 2, 14);
        let flagged = |name: &str| got.iter().find(|c| c.label == name).map(|c| c.deprecated);
        assert_eq!(flagged("beeg"), Some(true));
        let nerd = complete("t.doge", "so nerd\nbark nerd.\n", 2, 11);
        let nerd_flagged = |name: &str| nerd.iter().find(|c| c.label == name).map(|c| c.deprecated);
        assert_eq!(nerd_flagged("min"), Some(true));
        assert_eq!(nerd_flagged("round"), Some(false));
    }

    #[test]
    fn member_access_offers_module_members() {
        let src = "so nerd\nbark nerd.\n";
        let got = labels(src, 2, 11);
        assert!(got.contains(&"sqrt".to_string()));
        assert!(got.contains(&"floor".to_string()));
        // Not the top-level grab-bag: keywords do not appear after a dot.
        assert!(!got.contains(&"such".to_string()));
    }

    #[test]
    fn member_access_through_an_alias_offers_the_module_members() {
        let got = labels("so nerd aka n\nbark n.\n", 2, 8);
        assert!(got.contains(&"sqrt".to_string()));
        let got = labels("so nerd aka n\nbark n.(\n", 2, 8);
        assert!(got.contains(&"sqrt".to_string()));
        assert!(labels("so nerd aka n\nbark nerd.\n", 2, 11).is_empty());
    }

    #[test]
    fn member_access_on_a_class_offers_its_constants_and_its_parents() {
        let src =
            "many A:\n    so ONE = 1\nwow\nmany B much A:\n    so TWO = 2\nwow\nbark B.\nwow\n";
        let got = labels(src, 7, 8);
        assert!(
            got.contains(&"ONE".to_string()) && got.contains(&"TWO".to_string()),
            "{got:?}"
        );
    }

    #[test]
    fn member_access_on_unimported_module_is_empty() {
        assert!(labels("bark nerd.\n", 1, 11).is_empty());
    }

    #[test]
    fn import_position_offers_module_names() {
        let got = labels("so \n", 1, 4);
        assert!(got.contains(&"nerd".to_string()));
        assert!(got.contains(&"strings".to_string()));
        assert!(!got.contains(&"len".to_string()));
    }

    #[test]
    fn unparsable_buffer_falls_back_to_declared_names() {
        // A dangling `if` header does not parse, but declared names still surface.
        let src = "such total = 0\nif total >\n";
        let got = labels(src, 2, 11);
        assert!(got.contains(&"total".to_string()));
    }
}
