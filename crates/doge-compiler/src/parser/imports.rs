//! `so` lines: imports by name or path, with an optional `aka` alias, and
//! `so NAME = e` constants, which share their start.

use super::*;

impl Parser<'_> {
    /// `so` is contextual: `so NAME =` is a constant, bare `so NAME` is an
    /// import, and `so "path/to/mod.doge"` is a string-path import
    /// (docs/GRAMMAR.md).
    pub(super) fn parse_so(&mut self) -> Result<Stmt, Diagnostic> {
        let start = self.current_span();
        self.eat(TokenKind::So)?;

        if let TokenKind::Str(_) | TokenKind::StrInterp(_) = self.peek() {
            return self.parse_path_import(start);
        }

        let (name, name_span) = self.eat_ident("a name after so")?;
        let span = start.to(name_span);
        match self.peek() {
            TokenKind::Eq => {
                self.advance();
                let expr = self.parse_expr()?;
                self.eat(TokenKind::Newline)?;
                Ok(Stmt::ConstDecl {
                    name,
                    expr,
                    span,
                    slot: Res::Unresolved,
                })
            }
            TokenKind::Newline | TokenKind::Aka => {
                let alias = self.parse_alias(
                    &name,
                    &name[..name.chars().next().map_or(0, char::len_utf8)],
                )?;
                self.eat(TokenKind::Newline)?;
                Ok(Stmt::Import {
                    module: alias.as_ref().map_or(name, |(bound, _)| bound.clone()),
                    span: alias
                        .as_ref()
                        .map_or(span, |(_, alias)| span.to(alias.span)),
                    path: None,
                    alias: alias.map(|(_, alias)| alias),
                })
            }
            _ => Err(self
                .diag(
                    codes::UNEXPECTED_TOKEN,
                    self.current_span(),
                    format!(
                        "after so {name}, doge expects = (a constant) or a line end (an import)"
                    ),
                )
                .with_hint("so PI = 3.14, so math, or so \"lib/utils.doge\"")),
        }
    }

    /// An import's optional `aka NAME`: the name it binds instead of `of`.
    /// `example` is a name the hint suggests.
    fn parse_alias(
        &mut self,
        of: &str,
        example: &str,
    ) -> Result<Option<(String, Alias)>, Diagnostic> {
        if !self.is(&TokenKind::Aka) {
            return Ok(None);
        }
        self.advance();
        let TokenKind::Ident(bound) = self.peek().clone() else {
            return Err(self
                .diag(
                    codes::ALIAS_MISSING,
                    self.current_span(),
                    "doge expected a name after aka",
                )
                .with_hint(format!("so {of} aka {example}")));
        };
        let span = self.advance().span;
        let alias = Alias {
            of: of.to_string(),
            span,
        };
        Ok(Some((bound, alias)))
    }

    /// `so "path/to/mod.doge"`: the path is relative to the importing file, and
    /// its stem becomes the module's binding name.
    fn parse_path_import(&mut self, start: Span) -> Result<Stmt, Diagnostic> {
        let str_span = self.current_span();
        let span = start.to(str_span);
        let TokenKind::Str(raw) = self.advance().kind else {
            return Err(self
                .diag(
                    codes::IMPORT_INTERPOLATED,
                    str_span,
                    "an import path is a plain string, not an interpolated one",
                )
                .with_hint("write a fixed path: so \"lib/utils.doge\""));
        };
        let stem = self.import_path_stem(&raw, str_span)?;
        let alias = self.parse_alias(&format!("\"{raw}\""), &plain_name(&stem))?;
        self.eat(TokenKind::Newline)?;
        let (module, alias) = match alias {
            Some((bound, alias)) => (bound, Some(Alias { of: stem, ..alias })),
            None if !is_ident(&stem) => {
                return Err(self
                    .diag(
                        codes::IMPORT_PATH,
                        str_span,
                        "the file name in an import path must be a plain name (so it can bind the module)",
                    )
                    .with_hint(format!(
                        "name the module: so \"{raw}\" aka {}",
                        plain_name(&stem)
                    )));
            }
            None => (stem, None),
        };
        Ok(Stmt::Import {
            module,
            path: Some(raw),
            span: alias.as_ref().map_or(span, |alias| span.to(alias.span)),
            alias,
        })
    }

    /// Validate a string import path and return its file's stem. The rules keep
    /// paths portable: forward slashes only, relative, and ending in `.doge`.
    fn import_path_stem(&self, raw: &str, span: Span) -> Result<String, Diagnostic> {
        let bad = |message: &str, hint: &str| {
            self.diag(codes::IMPORT_PATH, span, message.to_string())
                .with_hint(hint.to_string())
        };

        if raw.contains('\\') {
            return Err(bad(
                "an import path uses / separators, not \\",
                "write forward slashes: so \"lib/utils.doge\"",
            ));
        }
        if raw.starts_with('/') {
            return Err(bad(
                "an import path is relative to this file, so it cannot start with /",
                "drop the leading /: so \"lib/utils.doge\"",
            ));
        }
        let Some(file) = raw.rsplit('/').next().filter(|f| !f.is_empty()) else {
            return Err(bad(
                "an import path needs a file name",
                "point at a .doge file: so \"lib/utils.doge\"",
            ));
        };
        let Some(stem) = file.strip_suffix(".doge") else {
            return Err(bad(
                "an import path names a .doge file",
                "add the extension: so \"lib/utils.doge\"",
            ));
        };
        if stem.is_empty() {
            return Err(bad(
                "an import path needs a file name",
                "point at a .doge file: so \"lib/utils.doge\"",
            ));
        }
        Ok(stem.to_string())
    }
}

/// `stem` made a plain name, for a hint: `shibe-math` becomes `shibe_math`.
fn plain_name(stem: &str) -> String {
    let name: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("_{name}")
    } else {
        name
    }
}

/// Whether `s` is a legal Doge identifier: a leading letter or `_`, then letters,
/// digits, or `_`. Mirrors the lexer's word rule ([`crate::lexer`]) so an import
/// path's stem can only bind a name the lexer would accept.
pub(crate) fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
