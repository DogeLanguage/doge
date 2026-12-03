//! Positions, ranges, and diagnostics between the compiler's byte offsets and
//! the protocol's lines and columns, in whichever encoding was negotiated.

use doge_compiler::{codes, Code, Severity, Span};
use lsp_types::{
    Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity, DiagnosticTag, Location,
    NumberOrString, Position, PositionEncodingKind, Range, Url,
};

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
/// labels as related information.
pub fn to_lsp_diagnostic(
    uri: &Url,
    index: &LineIndex<'_>,
    diag: &doge_compiler::Diagnostic,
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
        ..Default::default()
    }
}

fn severity(severity: Severity) -> DiagnosticSeverity {
    match severity {
        Severity::Error => DiagnosticSeverity::ERROR,
        Severity::Warning => DiagnosticSeverity::WARNING,
    }
}

fn tags(code: Code) -> Option<Vec<DiagnosticTag>> {
    UNNECESSARY_CODES
        .contains(&code.id)
        .then(|| vec![DiagnosticTag::UNNECESSARY])
}
