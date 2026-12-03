use doge_compiler::{Completion, CompletionKind, Severity};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionParams, Diagnostic, DiagnosticRelatedInformation,
    DiagnosticSeverity, Location, NumberOrString, Position, Range, Url,
};

use std::sync::{Mutex, PoisonError};

use crate::Documents;

/// Every error and warning the front end reports for the document.
pub fn diagnostics_for(uri: &Url, text: &str) -> Vec<Diagnostic> {
    let path = document_path(uri);
    let found = on_front_end_stack(|| match load_document(&path, text) {
        Ok(program) => doge_compiler::check_program(&program),
        Err(diags) => diags,
    });
    found
        .iter()
        .map(|diag| to_lsp_diagnostic(uri, &path, text, diag))
        .collect()
}

/// Runs `analyze` on a thread with the stack the front end needs, so a deeply
/// nested buffer gets its diagnostic instead of overflowing the server's stack.
/// Falls back to the current thread when no thread can be started.
fn on_front_end_stack<T: Send>(analyze: impl FnOnce() -> T + Send) -> T {
    let slot = Mutex::new(Some(analyze));
    let outcome = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(doge_compiler::FRONT_END_STACK_BYTES)
            .spawn_scoped(scope, || {
                let run = slot.lock().ok().and_then(|mut slot| slot.take());
                run.map(|run| run())
            })
            .map(|worker| worker.join())
    });
    match outcome {
        Ok(Ok(Some(result))) => result,
        Ok(Err(panic)) => std::panic::resume_unwind(panic),
        Ok(Ok(None)) | Err(_) => {
            let run = slot
                .into_inner()
                .unwrap_or_else(PoisonError::into_inner)
                .expect("compiler bug: the analysis neither ran nor stayed behind");
            run()
        }
    }
}

/// The server never fetches: path dependencies resolve from disk, and an unfetched
/// git dependency surfaces as one honest diagnostic pointing at `doge bark` rather
/// than a false "unknown module".
fn load_document(
    path: &str,
    text: &str,
) -> Result<doge_compiler::Program, doge_compiler::Diagnostics> {
    let start = std::path::Path::new(path)
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    match doge_compiler::discover_root(&start) {
        Some(root) => {
            let mut git = |_url: &str, _rev: &doge_compiler::GitRev| {
                Err("this git dependency isn't fetched yet".to_string())
            };
            let deps = doge_compiler::resolve_project(&root, &mut git)
                .map_err(doge_compiler::Diagnostics::from)?;
            doge_compiler::load_program_with_deps(path, text, deps)
        }
        None => doge_compiler::load(path, text),
    }
}

pub fn completions_for(docs: &Documents, params: &CompletionParams) -> Vec<CompletionItem> {
    let uri = &params.text_document_position.text_document.uri;
    let position = params.text_document_position.position;
    let Some(text) = docs.text(uri) else {
        return Vec::new();
    };
    let path = document_path(uri);
    let line = text
        .split('\n')
        .nth(position.line as usize)
        .unwrap_or_default();
    let col = char_column(line, position.character);
    // LSP positions are 0-based; the compiler's lines and columns are 1-based.
    on_front_end_stack(|| doge_compiler::complete(&path, text, position.line + 1, col + 1))
        .into_iter()
        .map(to_completion_item)
        .collect()
}

/// LSP columns count UTF-16 code units (the protocol's default encoding, which
/// every client supports); the compiler counts characters.
fn char_column(line: &str, utf16_col: u32) -> u32 {
    let mut units = 0;
    let mut chars = 0;
    for c in line.chars() {
        if units >= utf16_col {
            break;
        }
        units += c.len_utf16() as u32;
        chars += 1;
    }
    chars
}

/// The LSP position of byte `offset` in `text`, its column in UTF-16 code units.
fn position(text: &str, offset: u32) -> Position {
    let mut offset = (offset as usize).min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &text[..offset];
    let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
    let line = before.matches('\n').count() as u32;
    let character = before[line_start..].encode_utf16().count() as u32;
    Position::new(line, character)
}

fn range(text: &str, span: doge_compiler::Span) -> Range {
    Range::new(position(text, span.start), position(text, span.end))
}

/// A filesystem path, so imports resolve from disk; the raw URI for a non-file
/// document.
fn document_path(uri: &Url) -> String {
    uri.to_file_path()
        .ok()
        .and_then(|path| path.to_str().map(str::to_string))
        .unwrap_or_else(|| uri.to_string())
}

/// Keeps the meme headline, the code, and the `such fix` hint; labels become
/// related information. An error in another file (an import or `doge.toml`) is
/// anchored at the top of the active one, with its real location in the message.
fn to_lsp_diagnostic(
    uri: &Url,
    doc_path: &str,
    text: &str,
    diag: &doge_compiler::Diagnostic,
) -> Diagnostic {
    let same_file = diag.path == doc_path && !diag.is_file_level();
    let mut message = format!("{}\n\n{}", diag.headline(), diag.message);
    if !same_file {
        message.push_str(&format!("\n\nin {}", diag.path));
        if !diag.is_file_level() {
            message.push_str(&format!(":{}:{}", diag.span.line, diag.span.col));
        }
    }
    if let Some(hint) = &diag.hint {
        message.push_str(&format!("\n\nsuch fix: {hint}"));
    }
    let related: Vec<DiagnosticRelatedInformation> = diag
        .labels
        .iter()
        .filter(|_| same_file)
        .map(|label| DiagnosticRelatedInformation {
            location: Location::new(uri.clone(), range(text, label.span)),
            message: label.message.clone(),
        })
        .collect();

    Diagnostic {
        range: if same_file {
            range(text, diag.span)
        } else {
            Range::new(Position::new(0, 0), Position::new(0, 1))
        },
        severity: Some(match diag.severity() {
            Severity::Error => DiagnosticSeverity::ERROR,
            Severity::Warning => DiagnosticSeverity::WARNING,
        }),
        code: Some(NumberOrString::String(diag.code.id.to_string())),
        source: Some("doge".to_string()),
        message,
        related_information: (!related.is_empty()).then_some(related),
        ..Default::default()
    }
}

fn to_completion_item(completion: Completion) -> CompletionItem {
    CompletionItem {
        label: completion.label,
        kind: Some(to_completion_kind(completion.kind)),
        ..Default::default()
    }
}

fn to_completion_kind(kind: CompletionKind) -> CompletionItemKind {
    match kind {
        CompletionKind::Keyword => CompletionItemKind::KEYWORD,
        CompletionKind::Builtin | CompletionKind::Function => CompletionItemKind::FUNCTION,
        CompletionKind::Variable => CompletionItemKind::VARIABLE,
        CompletionKind::Module => CompletionItemKind::MODULE,
        CompletionKind::Member => CompletionItemKind::METHOD,
    }
}
