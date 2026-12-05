//! The requests: completion, hover, go to definition, find references, document
//! highlights, rename, outline, formatting, and quick fixes. Each maps a compiler answer to the protocol; the
//! analysis itself is `doge_compiler::Navigation` and friends.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use doge_compiler::{
    Navigation, Occurrence, OutlineItem, Program, Span, Symbol, SymbolKind as Kind, Target,
};
use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{
    CodeActionKind, CodeActionOrCommand, CodeActionParams, CodeActionResponse, CompletionItem,
    CompletionItemKind, CompletionItemTag, CompletionParams, CompletionResponse,
    DocumentFormattingParams, DocumentHighlight, DocumentHighlightKind, DocumentHighlightParams,
    DocumentSymbol, DocumentSymbolParams, DocumentSymbolResponse, GotoDefinitionParams,
    GotoDefinitionResponse, Hover, HoverContents, HoverParams, Location, MarkupContent, MarkupKind,
    PrepareRenameResponse, Range, ReferenceParams, RenameParams, SymbolKind,
    TextDocumentPositionParams, TextEdit, Url, WorkspaceEdit,
};

use crate::analysis::{document_path, normalize, Loaded};
use crate::convert::{quick_fix, LineIndex};
use crate::server::State;

/// A request that cannot be answered as asked, with the reason the user sees.
struct Refused(String);

type Answer<T> = Result<T, Refused>;

/// Read the request's parameters (a malformed one is `InvalidParams`, never a
/// dead server), run `handler`, and wrap its answer.
macro_rules! respond {
    ($state:expr, $request:expr, $handler:expr) => {
        match serde_json::from_value($request.params) {
            Ok(params) => match $handler($state, params) {
                Ok(result) => Response::new_ok($request.id, result),
                Err(Refused(message)) => {
                    Response::new_err($request.id, ErrorCode::RequestFailed as i32, message)
                }
            },
            Err(err) => Response::new_err(
                $request.id,
                ErrorCode::InvalidParams as i32,
                format!(
                    "doge-lsp could not read the {} parameters: {err}",
                    $request.method
                ),
            ),
        }
    };
}

pub fn answer(state: &mut State, request: Request) -> Response {
    match request.method.as_str() {
        "textDocument/completion" => respond!(state, request, completion),
        "textDocument/hover" => respond!(state, request, hover),
        "textDocument/definition" => respond!(state, request, definition),
        "textDocument/references" => respond!(state, request, references),
        "textDocument/documentHighlight" => respond!(state, request, highlights),
        "textDocument/prepareRename" => respond!(state, request, prepare_rename),
        "textDocument/rename" => respond!(state, request, rename),
        "textDocument/documentSymbol" => respond!(state, request, document_symbols),
        "textDocument/formatting" => respond!(state, request, formatting),
        "textDocument/codeAction" => respond!(state, request, code_actions),
        other => Response::new_err(
            request.id.clone(),
            ErrorCode::MethodNotFound as i32,
            format!("doge-lsp does not handle {other}"),
        ),
    }
}

fn open_text(state: &State, uri: &Url) -> Answer<String> {
    state
        .docs
        .get(uri)
        .map(|doc| doc.text.clone())
        .ok_or_else(|| Refused(format!("{uri} is not open")))
}

/// The open file at `at`, loaded with its imports and navigated, and the byte
/// offset of the cursor. `None` when its program does not load.
fn navigate(
    state: &mut State,
    at: &TextDocumentPositionParams,
) -> Answer<Option<(Program, Navigation, u32)>> {
    let text = open_text(state, &at.text_document.uri)?;
    let offset = LineIndex::new(&text, state.encoding).offset(at.position) as u32;
    let Loaded::Program(program) = state.load(&document_path(&at.text_document.uri), &text) else {
        return Ok(None);
    };
    let nav = Navigation::build(&program);
    Ok(Some((program, nav, offset)))
}

fn location(state: &State, program: &Program, file_id: u32, span: Span) -> Option<Location> {
    let file = program.files.get(file_id as usize)?;
    let uri = state.uri_for(&file.path)?;
    let index = LineIndex::new(&file.source, state.encoding);
    Some(Location::new(uri, index.range(span)))
}

fn completion(state: &mut State, params: CompletionParams) -> Answer<CompletionResponse> {
    let at = params.text_document_position;
    let text = open_text(state, &at.text_document.uri)?;
    let offset = LineIndex::new(&text, state.encoding).offset(at.position);
    let line_start = text[..offset].rfind('\n').map_or(0, |newline| newline + 1);
    let column = text[line_start..offset].chars().count() as u32;
    let path = document_path(&at.text_document.uri);
    let items = doge_compiler::complete(&path, &text, at.position.line + 1, column + 1)
        .into_iter()
        .map(|completion| CompletionItem {
            label: completion.label,
            kind: Some(match completion.kind {
                doge_compiler::CompletionKind::Keyword => CompletionItemKind::KEYWORD,
                doge_compiler::CompletionKind::Builtin
                | doge_compiler::CompletionKind::Function => CompletionItemKind::FUNCTION,
                doge_compiler::CompletionKind::Variable => CompletionItemKind::VARIABLE,
                doge_compiler::CompletionKind::Module => CompletionItemKind::MODULE,
                doge_compiler::CompletionKind::Member => CompletionItemKind::METHOD,
            }),
            tags: completion
                .deprecated
                .then(|| vec![CompletionItemTag::DEPRECATED]),
            ..Default::default()
        })
        .collect();
    Ok(CompletionResponse::Array(items))
}

fn hover(state: &mut State, params: HoverParams) -> Answer<Option<Hover>> {
    let Some((program, nav, offset)) = navigate(state, &params.text_document_position_params)?
    else {
        return Ok(None);
    };
    let Some(occurrence) = nav.at(0, offset) else {
        return Ok(None);
    };
    let Some(text) = doge_compiler::hover(&program, &nav, occurrence) else {
        return Ok(None);
    };
    let index = LineIndex::new(&program.files[0].source, state.encoding);
    Ok(Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: text,
        }),
        range: Some(index.range(occurrence.span)),
    }))
}

fn definition(
    state: &mut State,
    params: GotoDefinitionParams,
) -> Answer<Option<GotoDefinitionResponse>> {
    let Some((program, nav, offset)) = navigate(state, &params.text_document_position_params)?
    else {
        return Ok(None);
    };
    let (import, symbol) = match nav.at(0, offset).map(|o| o.target) {
        Some(Target::Symbol(id)) => (nav.symbols[id].import, Some(&nav.symbols[id])),
        Some(Target::Module(import)) => (Some(import), None),
        _ => return Ok(None),
    };
    let found = match (import, symbol) {
        (Some(doge_compiler::ImportOf::File(file)), _) => program
            .files
            .get(file as usize)
            .and_then(|f| state.uri_for(&f.path))
            .map(|uri| Location::new(uri, Range::default())),
        (_, Some(symbol)) => location(state, &program, symbol.file_id, symbol.span),
        (_, None) => None,
    };
    Ok(found.map(GotoDefinitionResponse::Scalar))
}

/// A symbol's identity across programs: its defining file and offset.
type Key = (PathBuf, u32);

fn key_of(program: &Program, symbol: &Symbol) -> Key {
    let path = &program.files[symbol.file_id as usize].path;
    (normalize(Path::new(path)), symbol.span.start)
}

/// Every occurrence of the symbol at the cursor, with what to call it and
/// whether renaming it to `new_name` (when given) is safe. A symbol other files
/// can name is searched for in every workspace file that mentions it.
struct Found {
    name: String,
    locations: Vec<(Location, bool)>,
    conflict: Option<String>,
    seen: HashSet<(Url, u32)>,
}

fn find(
    state: &mut State,
    program: &Program,
    nav: &Navigation,
    id: usize,
    new_name: Option<&str>,
) -> Found {
    let symbol = &nav.symbols[id];
    let mut found = Found {
        name: symbol.name.clone(),
        locations: Vec::new(),
        conflict: new_name.and_then(|name| nav.rename_conflict(id, name)),
        seen: HashSet::new(),
    };
    found.collect(state, program, nav, id);
    if !nav.is_exported(id) {
        return found;
    }
    let key = key_of(program, symbol);
    for path in state.workspace_files() {
        let Some(text) = state.file_text(&path) else {
            continue;
        };
        if !text.contains(&found.name) {
            continue;
        }
        let Loaded::Program(other) = state.load(&path.to_string_lossy(), &text) else {
            continue;
        };
        let other_nav = Navigation::build(&other);
        let same = (0..other_nav.symbols.len())
            .find(|candidate| key_of(&other, &other_nav.symbols[*candidate]) == key);
        if let Some(same) = same {
            if found.conflict.is_none() {
                found.conflict = new_name.and_then(|name| other_nav.rename_conflict(same, name));
            }
            found.collect(state, &other, &other_nav, same);
        }
    }
    found
}

impl Found {
    fn collect(&mut self, state: &State, program: &Program, nav: &Navigation, id: usize) {
        for occurrence in nav.references(id) {
            if let Some(at) = location(state, program, occurrence.file_id, occurrence.span) {
                if self.seen.insert((at.uri.clone(), occurrence.span.start)) {
                    self.locations.push((at, occurrence.definition));
                }
            }
        }
    }
}

fn references(state: &mut State, params: ReferenceParams) -> Answer<Option<Vec<Location>>> {
    let Some((program, nav, offset)) = navigate(state, &params.text_document_position)? else {
        return Ok(None);
    };
    let Some(Target::Symbol(id)) = nav.at(0, offset).map(|o| o.target) else {
        return Ok(None);
    };
    let found = find(state, &program, &nav, id, None);
    let include = params.context.include_declaration;
    Ok(Some(
        found
            .locations
            .into_iter()
            .filter(|(_, definition)| include || !definition)
            .map(|(at, _)| at)
            .collect(),
    ))
}

/// Every occurrence in the open file of what the name at the cursor refers to,
/// marked as a write where it binds or assigns the name.
fn highlights(
    state: &mut State,
    params: DocumentHighlightParams,
) -> Answer<Option<Vec<DocumentHighlight>>> {
    let Some((program, nav, offset)) = navigate(state, &params.text_document_position_params)?
    else {
        return Ok(None);
    };
    let index = LineIndex::new(&program.files[0].source, state.encoding);
    Ok(Some(
        nav.highlights(0, offset)
            .into_iter()
            .map(|occurrence| DocumentHighlight {
                range: index.range(occurrence.span),
                kind: Some(if occurrence.write {
                    DocumentHighlightKind::WRITE
                } else {
                    DocumentHighlightKind::READ
                }),
            })
            .collect(),
    ))
}

/// The renamable symbol under the cursor, or why there is none.
fn rename_target(nav: &Navigation, occurrence: &Occurrence) -> Answer<usize> {
    match occurrence.target {
        Target::Symbol(id) => match nav.rename_refusal(id) {
            Some(reason) => Err(Refused(format!("doge cannot rename this: {reason}"))),
            None => Ok(id),
        },
        Target::Builtin(builtin) => Err(Refused(format!(
            "doge cannot rename {}: it is a builtin",
            builtin.name
        ))),
        Target::BuiltinClass(name) => Err(Refused(format!(
            "doge cannot rename {name}: it is a built-in class"
        ))),
        Target::StdlibMember(module, member) => Err(Refused(format!(
            "doge cannot rename {}.{member}: it is part of the standard library",
            module.name
        ))),
        Target::Module(_) => Err(Refused(
            "doge cannot rename this: it names a module, so rename its file, or the name after aka"
                .to_string(),
        )),
    }
}

fn prepare_rename(
    state: &mut State,
    params: TextDocumentPositionParams,
) -> Answer<Option<PrepareRenameResponse>> {
    let Some((program, nav, offset)) = navigate(state, &params)? else {
        return Ok(None);
    };
    let Some(occurrence) = nav.at(0, offset) else {
        return Ok(None);
    };
    let id = rename_target(&nav, occurrence)?;
    let index = LineIndex::new(&program.files[0].source, state.encoding);
    Ok(Some(PrepareRenameResponse::RangeWithPlaceholder {
        range: index.range(occurrence.span),
        placeholder: nav.symbols[id].name.clone(),
    }))
}

fn rename(state: &mut State, params: RenameParams) -> Answer<Option<WorkspaceEdit>> {
    let Some((program, nav, offset)) = navigate(state, &params.text_document_position)? else {
        return Ok(None);
    };
    let Some(occurrence) = nav.at(0, offset) else {
        return Ok(None);
    };
    let id = rename_target(&nav, occurrence)?;
    let found = find(state, &program, &nav, id, Some(&params.new_name));
    if let Some(conflict) = found.conflict {
        return Err(Refused(format!(
            "doge cannot rename {} to {}: {conflict}",
            found.name, params.new_name
        )));
    }
    let mut changes: HashMap<Url, Vec<TextEdit>> = HashMap::new();
    for (at, _) in found.locations {
        changes
            .entry(at.uri)
            .or_default()
            .push(TextEdit::new(at.range, params.new_name.clone()));
    }
    Ok(Some(WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    }))
}

fn document_symbols(
    state: &mut State,
    params: DocumentSymbolParams,
) -> Answer<Option<DocumentSymbolResponse>> {
    let text = open_text(state, &params.text_document.uri)?;
    let path = document_path(&params.text_document.uri);
    let Ok(script) = doge_compiler::parse(&path, &text) else {
        return Ok(None);
    };
    let index = LineIndex::new(&text, state.encoding);
    let items = doge_compiler::outline(&path, &text, &script);
    Ok(Some(DocumentSymbolResponse::Nested(
        items
            .iter()
            .map(|item| to_document_symbol(&index, item))
            .collect(),
    )))
}

#[allow(deprecated)]
fn to_document_symbol(index: &LineIndex<'_>, item: &OutlineItem) -> DocumentSymbol {
    DocumentSymbol {
        name: item.name.clone(),
        detail: Some(item.detail.clone()),
        kind: match item.kind {
            Kind::Function => SymbolKind::FUNCTION,
            Kind::Object => SymbolKind::CLASS,
            Kind::Method => SymbolKind::METHOD,
            Kind::Constant => SymbolKind::CONSTANT,
            Kind::Parameter | Kind::Variable => SymbolKind::VARIABLE,
            Kind::Module => SymbolKind::MODULE,
        },
        tags: None,
        deprecated: None,
        range: index.range(item.range),
        selection_range: index.range(item.name_span),
        children: Some(
            item.children
                .iter()
                .map(|child| to_document_symbol(index, child))
                .collect(),
        ),
    }
}

/// The whole document, formatted as `doge fmt` would; nothing for a file that
/// does not parse, whose diagnostic already says why.
fn formatting(
    state: &mut State,
    params: DocumentFormattingParams,
) -> Answer<Option<Vec<TextEdit>>> {
    let text = open_text(state, &params.text_document.uri)?;
    let path = document_path(&params.text_document.uri);
    let Ok(formatted) = doge_compiler::format(&path, &text) else {
        return Ok(None);
    };
    if formatted == text {
        return Ok(Some(Vec::new()));
    }
    let range = LineIndex::new(&text, state.encoding).full_range();
    Ok(Some(vec![TextEdit::new(range, formatted)]))
}

/// The quick fixes of the diagnostics published on the document that touch the
/// requested range, unless the client asked only for other kinds of action.
fn code_actions(state: &mut State, params: CodeActionParams) -> Answer<Option<CodeActionResponse>> {
    let uri = &params.text_document.uri;
    let quickfix = CodeActionKind::QUICKFIX;
    let wanted = params.context.only.as_ref().is_none_or(|kinds| {
        kinds.iter().any(|kind| {
            let (kind, quickfix) = (kind.as_str(), quickfix.as_str());
            kind.is_empty() || quickfix == kind || quickfix.starts_with(&format!("{kind}."))
        })
    });
    let (Some(doc), Some(published)) = (state.docs.get(uri), state.published.get(uri)) else {
        return Ok(None);
    };
    if !wanted {
        return Ok(Some(Vec::new()));
    }
    let range = params.range;
    Ok(Some(
        published
            .iter()
            .filter(|diag| diag.range.start <= range.end && range.start <= diag.range.end)
            .filter_map(|diag| quick_fix(uri, doc.version, diag))
            .map(CodeActionOrCommand::CodeAction)
            .collect(),
    ))
}
