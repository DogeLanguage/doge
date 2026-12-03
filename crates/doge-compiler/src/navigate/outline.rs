use std::collections::HashSet;

use super::bind::{function_detail, source_text};
use super::locate::Tokens;
use super::SymbolKind;
use crate::ast::{child_funcdefs, for_each_child_block, FuncDefRef, Script, Stmt};
use crate::token::Span;

/// One entry of a file's outline.
#[derive(Debug, Clone)]
pub struct OutlineItem {
    pub name: String,
    pub kind: SymbolKind,
    pub detail: String,
    /// The whole definition, through its closing `wow`.
    pub range: Span,
    /// The name within `range`.
    pub name_span: Span,
    pub children: Vec<OutlineItem>,
}

/// The outline of a parsed file: its functions (with the functions nested in
/// them), objects (with their methods), constants, and top-level variables.
pub fn outline(path: &str, source: &str, script: &Script) -> Vec<OutlineItem> {
    let outliner = Outliner {
        source,
        tokens: Tokens::of(path, source),
    };
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    outliner.top_level(&script.stmts, &mut items, &mut seen);
    items
}

struct Outliner<'s> {
    source: &'s str,
    tokens: Tokens,
}

impl Outliner<'_> {
    fn top_level(&self, stmts: &[Stmt], items: &mut Vec<OutlineItem>, seen: &mut HashSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::FuncDef { .. } => items.extend(
                    FuncDefRef::of(stmt).and_then(|def| self.function(def, SymbolKind::Function)),
                ),
                Stmt::ObjDef {
                    name,
                    parent,
                    methods,
                    span,
                } => {
                    let Some(name_span) = self.tokens.name_from(span.start, name) else {
                        continue;
                    };
                    let children = methods
                        .iter()
                        .filter_map(FuncDefRef::of)
                        .filter_map(|def| self.function(def, SymbolKind::Method))
                        .collect();
                    items.push(OutlineItem {
                        name: name.clone(),
                        kind: SymbolKind::Object,
                        detail: match parent {
                            Some(parent) => format!("many {name} much {parent}"),
                            None => format!("many {name}"),
                        },
                        range: self.through_wow(*span, name_span),
                        name_span,
                        children,
                    });
                }
                Stmt::ConstDecl { name, expr, span } => {
                    if let Some(name_span) = self.tokens.name_from(span.start, name) {
                        items.push(OutlineItem {
                            name: name.clone(),
                            kind: SymbolKind::Constant,
                            detail: format!(
                                "so {name} = {}",
                                source_text(self.source, expr.span())
                            ),
                            range: span.to(expr.span()),
                            name_span,
                            children: Vec::new(),
                        });
                    }
                }
                Stmt::Decl {
                    names,
                    rest,
                    expr,
                    span,
                    ..
                } => {
                    let mut from = span.start;
                    for name in names.iter().chain(rest) {
                        let Some(name_span) = self.tokens.name_from(from, name) else {
                            continue;
                        };
                        from = name_span.end;
                        if seen.insert(name.clone()) {
                            items.push(OutlineItem {
                                name: name.clone(),
                                kind: SymbolKind::Variable,
                                detail: format!("such {name}"),
                                range: span.to(expr.span()),
                                name_span,
                                children: Vec::new(),
                            });
                        }
                    }
                }
                _ => for_each_child_block(stmt, &mut |block| self.top_level(block, items, seen)),
            }
        }
    }

    fn function(&self, def: FuncDefRef<'_>, kind: SymbolKind) -> Option<OutlineItem> {
        let name_span = self.tokens.name_from(def.span.start, def.name)?;
        Some(OutlineItem {
            name: def.name.to_string(),
            kind,
            detail: function_detail(self.source, &def),
            range: self.through_wow(def.span, name_span),
            name_span,
            children: child_funcdefs(def.body)
                .into_iter()
                .filter_map(|nested| self.function(nested, SymbolKind::Function))
                .collect(),
        })
    }

    /// From the start of `head` through the `wow` closing the block after `name`.
    fn through_wow(&self, head: Span, name: Span) -> Span {
        head.to(self.tokens.closing_wow(name.end).unwrap_or(name))
    }
}
