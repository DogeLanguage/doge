//! Candidates come from the same tables the checker and codegen use
//! ([`KEYWORDS`], [`BUILTINS`], [`MODULES`]) plus in-scope names from the AST, so
//! completion never drifts from what the compiler accepts.
//!
//! A mid-edit buffer often does not parse; then a best-effort token scan still
//! surfaces declared names. That scan is a fallback, not a second definition of
//! the binding rules, which live in the resolver ([`scope`]).
//!
//! In a project ([`complete_in_project`]), the members of the user modules and
//! dependencies the buffer imports are offered too, loaded as the compiler loads them.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::ast::{Script, Stmt};
use crate::builtins::BUILTINS;
use crate::keywords::KEYWORDS;
use crate::project::DependencyMap;
use crate::stdlib::{self, MODULES};
use crate::token::TokenKind;

mod scope;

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

/// Where a buffer sits: its project's resolved dependencies, and the editor's
/// unsaved files (by canonical path) to read instead of disk.
pub struct Surroundings<'a> {
    pub deps: &'a DependencyMap,
    pub overlay: &'a HashMap<PathBuf, String>,
}

/// The completion candidates offered at 1-based (`line`, `col`) in `source`
/// (named `path` for lexing), from the buffer alone.
pub fn complete(path: &str, source: &str, line: u32, col: u32) -> Vec<Completion> {
    complete_with(path, source, line, col, None)
}

/// [`complete`] for a file of a project: after `name.`, the members of a user
/// module or dependency it imports (`name.Class.` its constants), and after
/// `so `, the modules beside the file and the project's dependencies as well.
pub fn complete_in_project(
    path: &str,
    source: &str,
    line: u32,
    col: u32,
    around: &Surroundings,
) -> Vec<Completion> {
    complete_with(path, source, line, col, Some(around))
}

fn complete_with(
    path: &str,
    source: &str,
    line: u32,
    col: u32,
    around: Option<&Surroundings>,
) -> Vec<Completion> {
    match cursor_context(source, line, col) {
        Context::Member(base) => member_completions(path, source, &base, around),
        Context::Import => module_name_completions(path, around),
        Context::General => general_completions(path, source, line, col),
    }
}

/// What the text just before the cursor tells us to complete.
enum Context {
    /// `base.<partial>`: the members of `base` (`nerd`, `helper.Point`).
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
        while start > 0 && (is_ident_char(prefix[start - 1]) || prefix[start - 1] == '.') {
            start -= 1;
        }
        let base: String = prefix[start..dot].iter().collect();
        let base = base.trim_start_matches('.').to_string();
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

/// The members of what `base` names: a stdlib module or (with `around`) a user
/// module or dependency the buffer imports, or a class (`Class.`, `module.Class.`):
/// its constants. Anything else, such as an object variable, yields nothing
/// rather than misleading suggestions.
fn member_completions(
    path: &str,
    source: &str,
    base: &str,
    around: Option<&Surroundings>,
) -> Vec<Completion> {
    let (head, class) = match base.split_once('.') {
        Some((head, class)) => (head, Some(class)),
        None => (base, None),
    };
    let imports = imported_modules(path, source);
    if let (Some(module), None) = (
        imports.get(head).and_then(|name| stdlib::module(name)),
        class,
    ) {
        let funcs = module.funcs.iter().map(|f| (f.name, f.successor.is_some()));
        let consts = module.consts.iter().map(|(name, _)| (*name, false));
        return funcs
            .chain(consts)
            .map(|(name, old)| member(name, old))
            .collect();
    }
    let (script, _) = crate::parser::parse_recovering(path, source);
    let module = around.and_then(|around| imported_file(path, source, &script, head, around));
    match (module, class) {
        (Some(file), None) => {
            let table =
                crate::symbols::file_table_of(&file.script.stmts, HashMap::new(), HashMap::new());
            table
                .members
                .iter()
                .map(|name| member(name, false))
                .collect()
        }
        (Some(file), Some(class)) => class_consts(&file.script, class),
        (None, None) => class_consts(&script, head),
        (None, Some(_)) => Vec::new(),
    }
}

fn member(name: &str, deprecated: bool) -> Completion {
    Completion {
        label: name.to_string(),
        kind: CompletionKind::Member,
        deprecated,
    }
}

/// The file the buffer's `so <local>` imports, loaded with only that import so
/// the rest of a mid-edit buffer cannot stop it.
fn imported_file(
    path: &str,
    source: &str,
    script: &Script,
    local: &str,
    around: &Surroundings,
) -> Option<crate::modules::ProgramFile> {
    let import = script
        .stmts
        .iter()
        .find(|stmt| matches!(stmt, Stmt::Import { module, .. } if module == local))?;
    let imports = Script {
        stmts: vec![import.clone()],
    };
    let program =
        crate::modules::load_imports(path, source, imports, around.deps.clone(), around.overlay)
            .ok()?;
    let (_, id) = program.files[0]
        .user_imports
        .iter()
        .find(|(name, _)| name == local)?;
    let id = *id as usize;
    program.files.into_iter().nth(id)
}

/// The constants of the class `base` names in `script`, its parents' (in the
/// same file) included.
fn class_consts(script: &Script, base: &str) -> Vec<Completion> {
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
                out.push(member(name, false));
            }
        }
        next = parent
            .as_ref()
            .filter(|parent| parent.module.is_none() && seen.insert(format!("{parent}.")))
            .map(|parent| parent.name.clone());
    }
    out
}

/// The stdlib modules, and with `around` the modules beside the file and the
/// dependencies of its project.
fn module_name_completions(path: &str, around: Option<&Surroundings>) -> Vec<Completion> {
    let mut names: Vec<String> = MODULES.iter().map(|m| m.name.to_string()).collect();
    if let Some(around) = around {
        names.extend(crate::modules::importable_names(path, around.deps));
    }
    names
        .into_iter()
        .map(|label| Completion {
            label,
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
    for (name, kind) in scope::in_scope_names(path, source, line, col) {
        push(&mut out, name, kind);
    }
    out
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
mod tests;
