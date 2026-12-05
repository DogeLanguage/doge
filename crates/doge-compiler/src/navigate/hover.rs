use super::docs::{doc, DocKind};
use super::{ImportOf, Navigation, Occurrence, SymbolKind, Target};
use crate::modules::Program;
use crate::stdlib::Module;

/// The Markdown shown when hovering `occurrence`: the declaration or call shape
/// as Doge code, then what it is and its documentation.
pub fn hover(program: &Program, nav: &Navigation, occurrence: &Occurrence) -> Option<String> {
    match occurrence.target {
        Target::Symbol(id) => {
            let symbol = &nav.symbols[id];
            match symbol.import {
                Some(ImportOf::Stdlib(module)) => return Some(module_hover(module)),
                Some(ImportOf::File(file)) => {
                    let path = &program.files.get(file as usize)?.path;
                    return Some(format!("{}\n\nthe module `{path}`", code(&symbol.detail)));
                }
                None => {}
            }
            let mut text = code(&symbol.detail);
            let owner = symbol.owner.map(|owner| &nav.symbols[owner]);
            match (symbol.kind, owner) {
                (SymbolKind::Method, Some(class)) => {
                    text.push_str(&format!("\n\na method of `{}`", class.name));
                }
                (SymbolKind::Constant, Some(class)) => {
                    text.push_str(&format!("\n\na constant of `{}`", class.name));
                }
                (SymbolKind::Parameter, Some(function)) => {
                    text.push_str(&format!("\n\na parameter of `{}`", function.name));
                }
                (SymbolKind::Parameter, None) => {
                    text.push_str("\n\na parameter of a `much` function");
                }
                (SymbolKind::Object, _) => {
                    let init = symbol
                        .methods
                        .iter()
                        .map(|m| &nav.symbols[*m])
                        .find(|m| m.name == "init");
                    if let Some(init) = init {
                        text = code(&format!("{}\n    {}", symbol.detail, init.detail));
                    }
                }
                _ => {}
            }
            if let Some(comment) = &symbol.doc {
                text.push_str(&format!("\n\n{comment}"));
            }
            Some(text)
        }
        Target::Builtin(builtin) => {
            let mut text = code(&builtin.hint.replace(" or ", "\n"));
            if let Some(entry) = doc(DocKind::Builtin, builtin.name) {
                text.push_str(&format!("\n\n{}", entry.meaning));
            }
            Some(text)
        }
        Target::BuiltinClass(name) => {
            let header = match name {
                "Error" => "many Error:".to_string(),
                kind => format!("many {kind} much Error:"),
            };
            let mut text = code(&header);
            let summary = crate::diagnostics::explain(name).and_then(|entry| {
                entry
                    .split("\n\n")
                    .nth(1)
                    .map(|paragraph| paragraph.replace('\n', " "))
            });
            if let Some(summary) = summary {
                text.push_str(&format!("\n\n{summary}"));
            }
            Some(text)
        }
        Target::Module(ImportOf::Stdlib(module)) => Some(module_hover(module)),
        Target::Module(ImportOf::File(file)) => {
            let path = &program.files.get(file as usize)?.path;
            Some(format!("the module `{path}`"))
        }
        Target::StdlibMember(module, member) => {
            let shape = module
                .func(member)
                .map(|f| f.hint.replace(" or ", "\n"))
                .unwrap_or_else(|| format!("{}.{member}", module.name));
            let mut text = code(&shape);
            if let Some(entry) = doc(DocKind::Member, &format!("{}.{member}", module.name)) {
                text.push_str(&format!(
                    "\n\nreturns {}\n\n{}",
                    entry.returns, entry.meaning
                ));
            }
            Some(text)
        }
    }
}

fn module_hover(module: &Module) -> String {
    let mut text = code(&format!("so {}", module.name));
    if let Some(entry) = doc(DocKind::Module, module.name) {
        text.push_str(&format!("\n\n{}\n\n{}", entry.returns, entry.meaning));
    }
    text
}

fn code(text: &str) -> String {
    format!("```doge\n{text}\n```")
}
