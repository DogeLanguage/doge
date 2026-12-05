use num_bigint::BigInt;

use crate::ast::{BinOp, FormatSpec};

/// A source range: `start..end` are byte offsets into the file, `line`/`col` the
/// 1-based position of its first character and `end_line`/`end_col` the position
/// just past its last one. Columns count characters, not bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

impl Span {
    /// A range within one line: `chars` characters (`bytes` bytes) from 1-based
    /// column `col`, whose first byte is at offset `start`.
    pub(crate) fn on_line(line: u32, col: usize, start: usize, chars: usize, bytes: usize) -> Span {
        Span {
            start: offset(start),
            end: offset(start + bytes),
            line,
            col: offset(col),
            end_line: line,
            end_col: offset(col + chars),
        }
    }

    /// The empty range at the very end of `source`.
    pub(crate) fn end_of(source: &str) -> Span {
        let line = source.matches('\n').count() + 1;
        let last = source.rsplit('\n').next().unwrap_or_default();
        let col = last.strip_suffix('\r').unwrap_or(last).chars().count() + 1;
        Span::on_line(offset(line), col, source.len(), 0, 0)
    }

    /// The end of `self` that `text` covers, `self` ending with it on its last
    /// line: the member of an `obj.member` span.
    pub(crate) fn tail(self, text: &str) -> Span {
        Span {
            start: self.end.saturating_sub(offset(text.len())),
            line: self.end_line,
            col: self.end_col.saturating_sub(offset(text.chars().count())),
            ..self
        }
    }

    /// From the start of `self` to the end of `last`.
    pub fn to(self, last: Span) -> Span {
        Span {
            end: last.end,
            end_line: last.end_line,
            end_col: last.end_col,
            ..self
        }
    }
}

/// Positions are `u32`: a source file past 4 GiB clamps rather than wraps.
fn offset(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// One piece of an interpolated string literal (`"a {b} c"`): either literal
/// text or a `{…}` hole already lexed into its own token stream (with real
/// source spans, so downstream diagnostics point at the right column) and its
/// format spec, if it has one.
#[derive(Debug, Clone, PartialEq)]
pub enum StrSegment {
    Lit(String),
    Hole {
        tokens: Vec<Token>,
        spec: Option<FormatSpec>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Pls,
    Anyway,
    Aka,
    Bork,
    Bonk,
    Bark,
    Wow,
    Such,
    Much,
    Many,
    So,
    Very,
    Super,
    /// The fused `oh no` compound keyword.
    OhNo,

    If,
    Elif,
    Else,
    For,
    While,
    In,
    Return,
    Continue,
    And,
    Or,
    Not,
    True,
    False,
    None,

    Def,
    Class,
    Amaze,

    Ident(String),
    /// Arbitrary precision, so a literal larger than `i64` survives to codegen.
    Int(BigInt),
    Float(f64),
    Str(String),
    /// A string literal containing at least one `{…}` interpolation hole.
    StrInterp(Vec<StrSegment>),

    Plus,
    Minus,
    Star,
    StarStar,
    Slash,
    SlashSlash,
    Percent,
    Amp,
    Pipe,
    Caret,
    Tilde,
    Shl,
    Shr,
    EqEq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Eq,
    /// A compound assignment `op=`, e.g. `+=`, `//=`, `<<=`. Carries the binary
    /// operator applied before the store.
    AugAssign(BinOp),
    Colon,
    Bang,
    Comma,
    Dot,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,

    Newline,
    Indent,
    Dedent,
    Eof,
}

impl TokenKind {
    /// A short human-readable name for this kind, used when a diagnostic needs
    /// to name the token it did not expect.
    pub fn describe(&self) -> String {
        match self {
            // Spelled through the KEYWORDS table; listing the variants keeps this
            // match exhaustive, so a new keyword must be added here.
            TokenKind::Pls
            | TokenKind::Anyway
            | TokenKind::Aka
            | TokenKind::Bork
            | TokenKind::Bonk
            | TokenKind::Bark
            | TokenKind::Wow
            | TokenKind::Such
            | TokenKind::Much
            | TokenKind::Many
            | TokenKind::So
            | TokenKind::Very
            | TokenKind::Super
            | TokenKind::If
            | TokenKind::Elif
            | TokenKind::Else
            | TokenKind::For
            | TokenKind::While
            | TokenKind::In
            | TokenKind::Return
            | TokenKind::Continue
            | TokenKind::And
            | TokenKind::Or
            | TokenKind::Not
            | TokenKind::True
            | TokenKind::False
            | TokenKind::None
            | TokenKind::Def
            | TokenKind::Class
            | TokenKind::Amaze => crate::keywords::keyword_spelling(self)
                .expect("compiler bug: keyword token missing from KEYWORDS table")
                .into(),
            TokenKind::OhNo => "oh no".into(),
            TokenKind::Ident(name) => format!("name '{name}'"),
            TokenKind::Int(n) => format!("the number {n}"),
            TokenKind::Float(f) => format!("the number {}", float_spelling(*f)),
            TokenKind::Str(_) | TokenKind::StrInterp(_) => "a string".into(),
            TokenKind::Plus => "+".into(),
            TokenKind::Minus => "-".into(),
            TokenKind::Star => "*".into(),
            TokenKind::StarStar => "**".into(),
            TokenKind::Slash => "/".into(),
            TokenKind::SlashSlash => "//".into(),
            TokenKind::Percent => "%".into(),
            TokenKind::Amp => "&".into(),
            TokenKind::Pipe => "|".into(),
            TokenKind::Caret => "^".into(),
            TokenKind::Tilde => "~".into(),
            TokenKind::Shl => "<<".into(),
            TokenKind::Shr => ">>".into(),
            TokenKind::EqEq => "==".into(),
            TokenKind::NotEq => "!=".into(),
            TokenKind::Lt => "<".into(),
            TokenKind::LtEq => "<=".into(),
            TokenKind::Gt => ">".into(),
            TokenKind::GtEq => ">=".into(),
            TokenKind::Eq => "=".into(),
            TokenKind::AugAssign(op) => format!("{}=", op.symbol()),
            TokenKind::Colon => ":".into(),
            TokenKind::Bang => "!".into(),
            TokenKind::Comma => ",".into(),
            TokenKind::Dot => ".".into(),
            TokenKind::LParen => "(".into(),
            TokenKind::RParen => ")".into(),
            TokenKind::LBracket => "[".into(),
            TokenKind::RBracket => "]".into(),
            TokenKind::LBrace => "{".into(),
            TokenKind::RBrace => "}".into(),
            TokenKind::Newline => "the end of the line".into(),
            TokenKind::Indent => "more indentation".into(),
            TokenKind::Dedent => "less indentation".into(),
            TokenKind::Eof => "the end of the script".into(),
        }
    }
}

/// A Float literal's value as the runtime prints it. A literal is finite and
/// never negative, and for those Rust's `Debug` gives the same text: the
/// shortest digits, scientific outside decimal exponents -4 to 15, and `.0` on
/// a whole number. A test pins it.
pub(crate) fn float_spelling(value: f64) -> String {
    format!("{value:?}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keywords::{keyword_spelling, lookup, KEYWORDS};

    #[test]
    fn every_keyword_round_trips_through_lookup_and_describe() {
        for (spelling, kind) in KEYWORDS {
            assert_eq!(lookup(spelling).as_ref(), Some(kind));
            assert_eq!(keyword_spelling(kind), Some(*spelling));
            assert_eq!(kind.describe(), *spelling);
        }
    }

    #[test]
    fn non_keyword_tokens_have_no_keyword_spelling() {
        assert_eq!(keyword_spelling(&TokenKind::OhNo), None);
        assert_eq!(keyword_spelling(&TokenKind::Plus), None);
        assert_eq!(keyword_spelling(&TokenKind::Eof), None);
    }

    #[test]
    fn a_float_literal_reads_as_the_runtime_prints_it() {
        for (value, text) in [
            (3.0, "3.0"),
            (0.0, "0.0"),
            (0.0001, "0.0001"),
            (0.00001, "1e-5"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e16"),
            (1e300, "1e300"),
            (2.5e-7, "2.5e-7"),
            (2f64.powi(60), "1.152921504606847e18"),
            (f64::from_bits(1), "5e-324"),
        ] {
            assert_eq!(float_spelling(value), text);
            assert_eq!(
                TokenKind::Float(value).describe(),
                format!("the number {text}")
            );
        }
    }

    #[test]
    fn ohno_describes_as_two_words() {
        assert_eq!(TokenKind::OhNo.describe(), "oh no");
    }
}
