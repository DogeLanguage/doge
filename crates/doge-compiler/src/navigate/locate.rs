//! The AST keeps a definition's name as a string and a statement span that only
//! reaches its first line, so the exact range of each name is read back from the
//! file's tokens, searching from a position the AST does know.

use crate::token::{Span, StrSegment, Token, TokenKind};

/// One file's tokens, interpolation holes flattened in, in source order.
pub(super) struct Tokens {
    tokens: Vec<Token>,
}

impl Tokens {
    pub(super) fn of(path: &str, source: &str) -> Tokens {
        let mut tokens = Vec::new();
        flatten(
            crate::lexer::lex(path, source).unwrap_or_default(),
            &mut tokens,
        );
        tokens.sort_by_key(|token| token.span.start);
        Tokens { tokens }
    }

    fn is_name(token: &Token, name: &str) -> bool {
        matches!(&token.kind, TokenKind::Ident(ident) if ident == name)
    }

    /// The first `name` token that starts at or after byte `offset`.
    pub(super) fn name_from(&self, offset: u32, name: &str) -> Option<Span> {
        let first = self.tokens.partition_point(|t| t.span.start < offset);
        self.tokens[first..]
            .iter()
            .find(|t| Tokens::is_name(t, name))
            .map(|t| t.span)
    }

    /// The last `name` token that ends at or before byte `offset`.
    pub(super) fn name_before(&self, offset: u32, name: &str) -> Option<Span> {
        let end = self.tokens.partition_point(|t| t.span.end <= offset);
        self.tokens[..end]
            .iter()
            .rev()
            .find(|t| Tokens::is_name(t, name))
            .map(|t| t.span)
    }

    /// The first string literal token at or after byte `offset`.
    pub(super) fn string_from(&self, offset: u32) -> Option<Span> {
        let first = self.tokens.partition_point(|t| t.span.start < offset);
        self.tokens[first..]
            .iter()
            .find(|t| matches!(t.kind, TokenKind::Str(_)))
            .map(|t| t.span)
    }

    /// The caught error's name of the `pls` starting at `pls`: its `oh no` is the
    /// first one after it at the same column, since the two close one block.
    pub(super) fn caught_name(&self, pls: Span, name: &str) -> Option<Span> {
        let first = self.tokens.partition_point(|t| t.span.start <= pls.start);
        let oh_no = self.tokens[first..]
            .iter()
            .find(|t| t.kind == TokenKind::OhNo && t.span.col == pls.col)?;
        self.name_from(oh_no.span.end, name)
    }

    /// The `wow` closing the block that opens after byte `header`: the first
    /// indented block after it, followed to its dedent.
    pub(super) fn closing_wow(&self, header: u32) -> Option<Span> {
        let first = self.tokens.partition_point(|t| t.span.start < header);
        let mut depth = 0usize;
        let mut opened = false;
        for token in &self.tokens[first..] {
            match token.kind {
                TokenKind::Indent => {
                    depth += 1;
                    opened = true;
                }
                TokenKind::Dedent => depth = depth.saturating_sub(1),
                TokenKind::Wow if opened && depth == 0 => return Some(token.span),
                _ => {}
            }
        }
        None
    }
}

fn flatten(tokens: Vec<Token>, out: &mut Vec<Token>) {
    for token in tokens {
        if let TokenKind::StrInterp(segments) = &token.kind {
            for segment in segments {
                if let StrSegment::Hole(hole) = segment {
                    flatten(hole.clone(), out);
                }
            }
        }
        out.push(token);
    }
}
