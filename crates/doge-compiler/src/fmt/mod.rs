//! Works over tokens rather than the AST because the AST carries no comments. It
//! never adds or removes line breaks, so the only change is whitespace. A safety
//! net re-lexes the result and refuses any output whose token stream or comments
//! differ from the input, so formatting can never change what a script means.

use crate::diagnostics::{codes, split_source_lines, Diagnostic, Diagnostics};
use crate::lexer::{self, Comment};
use crate::token::{Span, StrSegment, Token, TokenKind};

#[cfg(test)]
mod tests;

const INDENT: &str = "    ";

pub(crate) fn format(path: &str, source: &str) -> Result<String, Diagnostics> {
    // Reflowing broken source could only make its diagnostics harder to read.
    crate::parser::parse(path, source)?;

    let lexer::Lexed {
        tokens, comments, ..
    } = lexer::lex(path, source);
    let src_lines = split_source_lines(source);
    let formatted = render(&tokens, &comments, &src_lines);

    // A changed token stream or dropped comment is a compiler bug: report it
    // rather than emit a script that means something different.
    let relexed = lexer::lex(path, &formatted);
    if relexed.diags.is_empty() {
        let (new_tokens, new_comments) = (relexed.tokens, relexed.comments);
        let tokens_match = tokens.len() == new_tokens.len()
            && tokens
                .iter()
                .zip(&new_tokens)
                .all(|(a, b)| same_kind(&a.kind, &b.kind));
        let comments_match = comments
            .iter()
            .map(|c| &c.text)
            .eq(new_comments.iter().map(|c| &c.text));
        if tokens_match && comments_match {
            return Ok(with_line_endings_of(source, formatted));
        }
    }
    Err(compiler_bug(path).into())
}

/// A file whose first line ends in CRLF keeps CRLF endings, as rustfmt's
/// `newline_style = "Auto"` does, so a Windows checkout stays formatted.
fn with_line_endings_of(source: &str, formatted: String) -> String {
    match source.find('\n') {
        Some(newline) if source[..newline].ends_with('\r') => formatted.replace('\n', "\r\n"),
        _ => formatted,
    }
}

/// One physical output line built from code tokens (a logical statement split
/// across brackets becomes several of these).
struct CodeLine {
    /// The source line these tokens came from.
    src_line: u32,
    /// The source line the last of them ends on: past `src_line` only after a
    /// multiline string.
    last_line: u32,
    /// Indentation, in [`INDENT`] units.
    indent: usize,
    /// The block-nesting depth of the enclosing statement (used to place
    /// own-line comments; equal for every physical line of one statement).
    depth: usize,
    /// It continues the statement of the code line before it, inside brackets.
    continues: bool,
    text: String,
    /// A `#` comment that trailed these tokens on the same source line.
    trailing: Option<String>,
}

fn render(tokens: &[Token], comments: &[Comment], src_lines: &[String]) -> String {
    let mut code_lines = build_code_lines(tokens, src_lines, comments);

    let code_src: std::collections::HashSet<u32> = code_lines.iter().map(|c| c.last_line).collect();
    for comment in comments {
        if let Some(line) = code_lines.iter_mut().find(|l| l.last_line == comment.line) {
            line.trailing = Some(comment.text.clone());
        }
    }

    // Merge code lines and own-line comments into one source-ordered list of
    // (first source line, last source line, indent units, rendered body).
    let mut items: Vec<(u32, u32, usize, String)> = Vec::new();
    for line in &code_lines {
        let body = match &line.trailing {
            Some(comment) => format!("{}  #{}", line.text, comment),
            None => line.text.clone(),
        };
        items.push((line.src_line, line.last_line, line.indent, body));
    }
    for comment in comments {
        if code_src.contains(&comment.line) {
            continue; // trailing comment, already attached above
        }
        let depth = own_line_comment_depth(comment, &code_lines);
        items.push((
            comment.line,
            comment.line,
            depth,
            format!("#{}", comment.text),
        ));
    }
    items.sort_by_key(|(line, _, _, _)| *line);

    // Assemble, capping runs of blank source lines at a single blank line (and so
    // trimming any leading or trailing blanks, since nothing precedes the first
    // item or follows the last).
    let mut out = String::new();
    let mut prev_line: Option<u32> = None;
    for (src_line, last_line, indent, body) in &items {
        if let Some(prev) = prev_line {
            if *src_line > prev + 1 {
                out.push('\n');
            }
        }
        out.push_str(&INDENT.repeat(*indent));
        out.push_str(body);
        out.push('\n');
        prev_line = Some(*last_line);
    }
    out
}

fn build_code_lines(tokens: &[Token], src_lines: &[String], comments: &[Comment]) -> Vec<CodeLine> {
    let mut lines: Vec<CodeLine> = Vec::new();

    let mut block_depth = 0usize;
    // Bracket nesting as tokens are emitted; its length is the depth, and the top
    // tells a `:` whether it is a slice colon (`[`) or a dict colon (`{`).
    let mut brackets: Vec<char> = Vec::new();

    let mut buf = String::new();
    let mut line_src = 0u32;
    let mut line_last = 0u32;
    let mut line_indent = 0usize;
    // Whether the physical line being built is a bracket continuation of an
    // earlier line of the same statement (not the statement's first line).
    let mut is_continuation = false;

    // Carried across the physical lines of one statement; reset at each Newline.
    let mut prev_kind: Option<TokenKind> = None;
    let mut prev_unary = false;
    // The bracket depth of each `much` whose `:` is still to come, and whether
    // the token just emitted is such a `:`, which a space follows even in `[`.
    let mut open_headers: Vec<usize> = Vec::new();
    let mut header_colon = false;

    for (k, tok) in tokens.iter().enumerate() {
        match &tok.kind {
            TokenKind::Indent => block_depth += 1,
            TokenKind::Dedent => block_depth = block_depth.saturating_sub(1),
            TokenKind::Newline | TokenKind::Eof => {
                flush(
                    &mut lines,
                    &mut buf,
                    (line_src, line_last),
                    line_indent,
                    (block_depth, is_continuation),
                );
                prev_kind = None;
                prev_unary = false;
                is_continuation = false;
                open_headers.clear();
            }
            _ => {
                let line_break = !buf.is_empty() && tok.span.line != line_last;
                if line_break {
                    flush(
                        &mut lines,
                        &mut buf,
                        (line_src, line_last),
                        line_indent,
                        (block_depth, is_continuation),
                    );
                    is_continuation = true;
                }
                if buf.is_empty() {
                    line_src = tok.span.line;
                    line_indent = if is_continuation {
                        // Continuation lines sit under the brackets still open from
                        // earlier lines; a line that opens with a closer dedents to
                        // the level of its opener.
                        let first_is_closer = matches!(
                            tok.kind,
                            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace
                        );
                        let open = if first_is_closer {
                            brackets.len().saturating_sub(1)
                        } else {
                            brackets.len()
                        };
                        block_depth + open
                    } else {
                        block_depth
                    };
                }

                line_last = tok.span.end_line.max(tok.span.line);
                let text = render_token_text(tokens, k, src_lines, comments);
                if buf.is_empty() {
                    buf.push_str(&text);
                } else {
                    let tight_colon = !header_colon && brackets.last() == Some(&'[');
                    buf.push_str(sep(
                        prev_kind
                            .as_ref()
                            .expect("compiler bug: non-empty line has a prev token"),
                        &tok.kind,
                        tight_colon,
                        prev_unary,
                    ));
                    buf.push_str(&text);
                }

                header_colon = false;
                match tok.kind {
                    TokenKind::Much => open_headers.push(brackets.len()),
                    TokenKind::Colon if open_headers.last() == Some(&brackets.len()) => {
                        open_headers.pop();
                        header_colon = true;
                    }
                    _ => {}
                }

                match tok.kind {
                    TokenKind::LParen => brackets.push('('),
                    TokenKind::LBracket => brackets.push('['),
                    TokenKind::LBrace => brackets.push('{'),
                    TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                        brackets.pop();
                    }
                    _ => {}
                }

                prev_unary = is_unary(&tok.kind, prev_kind.as_ref());
                prev_kind = Some(tok.kind.clone());
            }
        }
    }
    lines
}

fn flush(
    lines: &mut Vec<CodeLine>,
    buf: &mut String,
    (src_line, last_line): (u32, u32),
    indent: usize,
    (depth, continues): (usize, bool),
) {
    if !buf.is_empty() {
        lines.push(CodeLine {
            src_line,
            last_line,
            indent,
            depth,
            continues,
            text: std::mem::take(buf),
            trailing: None,
        });
    }
}

/// The rendered text of one token: identifiers and literals keep their exact
/// source spelling; every operator, keyword, and punctuation mark renders from
/// the one keyword/spelling table via [`TokenKind::describe`].
fn render_token_text(
    tokens: &[Token],
    k: usize,
    src_lines: &[String],
    comments: &[Comment],
) -> String {
    match &tokens[k].kind {
        TokenKind::Ident(name) => name.clone(),
        TokenKind::Int(_) | TokenKind::Float(_) | TokenKind::Str(_) | TokenKind::StrInterp(_) => {
            slice_literal(tokens, k, src_lines, comments)
        }
        other => other.describe(),
    }
}

/// Slice a literal verbatim from its source line: its decoded value (an escaped
/// string, a parsed float) would not round-trip to the same spelling. The text
/// runs from the token's column to the next token on the line, or to a trailing
/// comment, or to the end of the line.
fn slice_literal(tokens: &[Token], k: usize, src_lines: &[String], comments: &[Comment]) -> String {
    let tok = &tokens[k];
    let line = tok.span.line;
    if tok.span.end_line > line {
        return slice_multiline(tok.span, src_lines);
    }
    let chars: Vec<char> = src_lines
        .get((line as usize).saturating_sub(1))
        .map(|l| l.chars().collect())
        .unwrap_or_default();
    let start = tok.span.col.saturating_sub(1) as usize;

    let mut end = chars.len();
    if let Some(next) = tokens.get(k + 1) {
        if next.span.line == line && !matches!(next.kind, TokenKind::Eof) {
            end = end.min(next.span.col.saturating_sub(1) as usize);
        }
    }
    if let Some(comment) = comments.iter().find(|c| c.line == line) {
        end = end.min(comment.col.saturating_sub(1) as usize);
    }
    let end = end.clamp(start, chars.len());
    chars[start..end]
        .iter()
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// A multiline string as written, content lines and their indentation
/// untouched: they are the string's text.
fn slice_multiline(span: Span, src_lines: &[String]) -> String {
    let line = |number: u32| {
        src_lines
            .get((number as usize).saturating_sub(1))
            .map_or("", String::as_str)
    };
    let opening: String = line(span.line)
        .chars()
        .skip(span.col.saturating_sub(1) as usize)
        .collect();
    let mut text = opening.trim_end().to_string();
    for number in span.line + 1..span.end_line {
        text.push('\n');
        text.push_str(line(number));
    }
    text.push('\n');
    text.extend(
        line(span.end_line)
            .chars()
            .take(span.end_col.saturating_sub(1) as usize),
    );
    text
}

/// Whether a space separates two adjacent tokens on the same line. The default is
/// a single space; the exceptions are the tight forms: member access, call/index
/// parentheses, unary operators, bracket interiors, and slice colons (a `:` in
/// `[`, `tight_colon`, unless it ends a `much` function's parameters).
fn sep(prev: &TokenKind, cur: &TokenKind, tight_colon: bool, prev_unary: bool) -> &'static str {
    if matches!(prev, TokenKind::Dot) || matches!(cur, TokenKind::Dot) {
        return "";
    }
    if matches!(
        cur,
        TokenKind::Comma
            | TokenKind::RParen
            | TokenKind::RBracket
            | TokenKind::RBrace
            | TokenKind::Colon
            | TokenKind::Bang
    ) {
        return "";
    }
    if matches!(
        prev,
        TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace
    ) {
        return "";
    }
    if prev_unary {
        return "";
    }
    if matches!(cur, TokenKind::LParen | TokenKind::LBracket) && is_value(prev) {
        return "";
    }
    if matches!(prev, TokenKind::Colon) && tight_colon {
        return "";
    }
    " "
}

/// Whether a `-` or `~` at this position is a unary (prefix) operator: `~` always
/// is, and `-` is unless it follows a value (making it subtraction).
fn is_unary(kind: &TokenKind, prev: Option<&TokenKind>) -> bool {
    match kind {
        TokenKind::Tilde => true,
        TokenKind::Minus => !prev.map(is_value).unwrap_or(false),
        _ => false,
    }
}

/// Whether a token can end an expression, so a following `(`/`[` is a call/index
/// and a following `-` is subtraction.
fn is_value(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Ident(_)
            | TokenKind::Int(_)
            | TokenKind::Float(_)
            | TokenKind::Str(_)
            | TokenKind::StrInterp(_)
            | TokenKind::RParen
            | TokenKind::RBracket
            | TokenKind::RBrace
            | TokenKind::True
            | TokenKind::False
            | TokenKind::None
            | TokenKind::Super
    )
}

/// The indentation for an own-line comment: its original indentation snapped to
/// the four-space grid, clamped to the block depths of the code lines that
/// surround it, so a comment keeps sitting with the code it was written against.
/// Inside brackets, where the next line continues a statement, it is clamped to
/// the indentation of the lines around it instead.
fn own_line_comment_depth(comment: &Comment, code_lines: &[CodeLine]) -> usize {
    let prev = code_lines.iter().rfind(|l| l.src_line < comment.line);
    let next = code_lines.iter().find(|l| l.src_line > comment.line);
    let inside = next.is_some_and(|l| l.continues);
    let level = |line: &CodeLine| if inside { line.indent } else { line.depth };
    let (prev, next) = (prev.map(level), next.map(level));
    let (lo, hi) = match (prev, next) {
        (Some(p), Some(n)) => (p.min(n), p.max(n)),
        (Some(d), None) | (None, Some(d)) => (d, d),
        (None, None) => (0, 0),
    };
    let width = comment.col.saturating_sub(1) as usize;
    let snapped = (width + INDENT.len() / 2) / INDENT.len();
    snapped.clamp(lo, hi)
}

/// Compare two token kinds ignoring source positions. Only [`TokenKind::StrInterp`]
/// needs special handling: it carries the lexed tokens of its `{…}` holes, whose
/// spans legitimately shift when reflowing adds or removes lines, so the holes are
/// compared by their inner kinds rather than by `==`.
fn same_kind(a: &TokenKind, b: &TokenKind) -> bool {
    match (a, b) {
        (TokenKind::StrInterp(sa), TokenKind::StrInterp(sb)) => {
            sa.len() == sb.len() && sa.iter().zip(sb).all(|(x, y)| same_segment(x, y))
        }
        _ => a == b,
    }
}

fn same_segment(a: &StrSegment, b: &StrSegment) -> bool {
    match (a, b) {
        (StrSegment::Lit(x), StrSegment::Lit(y)) => x == y,
        (
            StrSegment::Hole {
                tokens: x,
                spec: x_spec,
            },
            StrSegment::Hole {
                tokens: y,
                spec: y_spec,
            },
        ) => {
            x.len() == y.len()
                && x.iter().zip(y).all(|(p, q)| same_kind(&p.kind, &q.kind))
                && x_spec.as_ref().map(ToString::to_string)
                    == y_spec.as_ref().map(ToString::to_string)
        }
        _ => false,
    }
}

fn compiler_bug(path: &str) -> Diagnostic {
    Diagnostic::new(
        codes::FORMATTER_BUG,
        path,
        Span::default(),
        "",
        "the formatter changed this script's meaning: this is a doge bug, not your code",
    )
    .with_hint("pls report it at https://github.com/DogeLanguage/doge/issues")
}
