//! Positions, ranges, and diagnostics between the compiler's byte offsets and
//! the protocol's lines and columns, in whichever encoding was negotiated.

use std::collections::HashMap;

use doge_compiler::{codes, Code, Severity, Span, Suggestion};
use lsp_types::{
    CodeAction, CodeActionKind, Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity,
    DiagnosticTag, Location, NumberOrString, Position, PositionEncodingKind, Range, TextEdit, Url,
    WorkspaceEdit,
};
use serde_json::{json, Value};

/// What a protocol column counts. UTF-8 when the client offers it, since the
/// compiler's offsets are bytes; otherwise the protocol's default, UTF-16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
}

impl Encoding {
    pub fn negotiate(offered: Option<&[PositionEncodingKind]>) -> Encoding {
        match offered {
            Some(kinds) if kinds.contains(&PositionEncodingKind::UTF8) => Encoding::Utf8,
            _ => Encoding::Utf16,
        }
    }

    pub fn kind(self) -> PositionEncodingKind {
        match self {
            Encoding::Utf8 => PositionEncodingKind::UTF8,
            Encoding::Utf16 => PositionEncodingKind::UTF16,
        }
    }

    fn width(self, c: char) -> u32 {
        match self {
            Encoding::Utf8 => c.len_utf8() as u32,
            Encoding::Utf16 => c.len_utf16() as u32,
        }
    }
}

/// One text, ready to turn byte offsets into positions and back.
pub struct LineIndex<'t> {
    text: &'t str,
    line_starts: Vec<usize>,
    encoding: Encoding,
}

impl<'t> LineIndex<'t> {
    pub fn new(text: &'t str, encoding: Encoding) -> LineIndex<'t> {
        let line_starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        LineIndex {
            text,
            line_starts,
            encoding,
        }
    }

    pub fn position(&self, offset: u32) -> Position {
        let mut offset = (offset as usize).min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line = self.line_starts.partition_point(|start| *start <= offset) - 1;
        let character = self.text[self.line_starts[line]..offset]
            .chars()
            .map(|c| self.encoding.width(c))
            .sum();
        Position::new(line as u32, character)
    }

    /// The byte offset of `position`; a column past the end of its line is the
    /// line's end, and a line past the end of the text is the text's end.
    pub fn offset(&self, position: Position) -> usize {
        let Some(&start) = self.line_starts.get(position.line as usize) else {
            return self.text.len();
        };
        let line = self.text[start..].split('\n').next().unwrap_or_default();
        let mut units = 0;
        for (at, c) in line.char_indices() {
            if units >= position.character {
                return start + at;
            }
            units += self.encoding.width(c);
        }
        start + line.len()
    }

    pub fn range(&self, span: Span) -> Range {
        Range::new(self.position(span.start), self.position(span.end))
    }

    /// The text `span` covers.
    pub fn slice(&self, span: Span) -> &'t str {
        self.text
            .get(span.start as usize..span.end as usize)
            .unwrap_or_default()
    }

    /// The whole text.
    pub fn full_range(&self) -> Range {
        Range::new(Position::new(0, 0), self.position(self.text.len() as u32))
    }
}

/// Warning codes for code that does nothing, which editors fade out.
const UNNECESSARY_CODES: &[&str] = &[
    codes::UNREACHABLE_CODE.id,
    codes::UNUSED_VARIABLE.id,
    codes::UNUSED_IMPORT.id,
];

/// A compiler diagnostic in the protocol's terms, on `uri` whose text is
/// `index`: the meme headline, the message, and the `such fix` hint, with its
/// labels as related information. Its machine-applicable fix, if any, goes in
/// `data` for [`quick_fix`], stamped with `version`, the version of the open
/// buffer `index` holds.
pub fn to_lsp_diagnostic(
    uri: &Url,
    index: &LineIndex<'_>,
    diag: &doge_compiler::Diagnostic,
    version: Option<i32>,
) -> Diagnostic {
    let mut message = format!("{}\n\n{}", diag.headline(), diag.message);
    if let Some(hint) = &diag.hint {
        message.push_str(&format!("\n\nsuch fix: {hint}"));
    }
    let related: Vec<DiagnosticRelatedInformation> = diag
        .labels
        .iter()
        .map(|label| DiagnosticRelatedInformation {
            location: Location::new(uri.clone(), index.range(label.span)),
            message: label.message.clone(),
        })
        .collect();
    let range = if diag.is_file_level() {
        Range::new(Position::new(0, 0), Position::new(0, 0))
    } else {
        index.range(diag.span)
    };
    Diagnostic {
        range,
        severity: Some(severity(diag.severity())),
        code: Some(NumberOrString::String(diag.code.id.to_string())),
        source: Some("doge".to_string()),
        message,
        related_information: (!related.is_empty()).then_some(related),
        tags: tags(diag.code),
        data: diag
            .suggestion
            .as_ref()
            .map(|fix| fix_data(index, fix, version)),
        ..Default::default()
    }
}

fn fix_data(index: &LineIndex<'_>, fix: &Suggestion, version: Option<i32>) -> Value {
    let original = index.slice(fix.span).trim();
    let replacement = fix.replacement.trim();
    let title = if replacement.is_empty() {
        format!("Remove `{original}`")
    } else if original.is_empty() {
        format!("Insert `{replacement}`")
    } else {
        format!("Replace `{original}` with `{replacement}`")
    };
    let edit = TextEdit::new(index.range(fix.span), fix.replacement.clone());
    json!({ "fix": { "title": title, "edit": edit, "version": version } })
}

/// The quick fix applying the fix [`to_lsp_diagnostic`] stored on `diag`, a
/// diagnostic published on `uri`, whose open buffer is at `version`. A fix
/// computed for another version would edit the wrong text, so there is none.
/// It is the diagnostic's only fix, so it is the preferred one.
pub fn quick_fix(uri: &Url, version: i32, diag: &Diagnostic) -> Option<CodeAction> {
    let fix = diag.data.as_ref()?.get("fix")?;
    if fix.get("version")?.as_i64()? != i64::from(version) {
        return None;
    }
    let title = fix.get("title")?.as_str()?.to_string();
    let edit: TextEdit = serde_json::from_value(fix.get("edit")?.clone()).ok()?;
    Some(CodeAction {
        title,
        kind: Some(CodeActionKind::QUICKFIX),
        diagnostics: Some(vec![diag.clone()]),
        edit: Some(WorkspaceEdit {
            changes: Some(HashMap::from([(uri.clone(), vec![edit])])),
            ..Default::default()
        }),
        is_preferred: Some(true),
        ..Default::default()
    })
}

fn severity(severity: Severity) -> DiagnosticSeverity {
    match severity {
        Severity::Error => DiagnosticSeverity::ERROR,
        Severity::Warning => DiagnosticSeverity::WARNING,
    }
}

/// Editors strike these through.
const DEPRECATED_CODES: &[&str] = &[codes::DEPRECATED_MEMBER.id];

fn tags(code: Code) -> Option<Vec<DiagnosticTag>> {
    if UNNECESSARY_CODES.contains(&code.id) {
        Some(vec![DiagnosticTag::UNNECESSARY])
    } else if DEPRECATED_CODES.contains(&code.id) {
        Some(vec![DiagnosticTag::DEPRECATED])
    } else {
        None
    }
}
