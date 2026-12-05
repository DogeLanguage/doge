use std::fmt;

use crate::token::Span;

/// The format types a spec may end with, by letter.
pub const FORMAT_TYPES: [char; 7] = ['f', 'e', '%', 'x', 'X', 'o', 'b'];

/// The format types that write digits after a point, so a precision means something.
pub const DECIMAL_TYPES: [char; 3] = ['f', 'e', '%'];

/// The format spec after the `:` of an interpolation hole (`"{price:,.2f}"`),
/// read and shape-checked by the lexer (docs/SYNTAX.md, format specs), each part
/// in the spec's own spelling. Whether it suits the hole's value is only known
/// at run time, where `doge_runtime::FormatSpec` carries the same parts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormatSpec {
    /// The padding character, when the spec names one before its align.
    pub fill: Option<char>,
    /// `<`, `>`, or `^`.
    pub align: Option<char>,
    /// `-`, `+`, or a space.
    pub sign: Option<char>,
    /// The `0` flag: pad a number with zeros after its sign.
    pub zero: bool,
    /// The least width in characters; `u16` bounds it as the lexer does.
    pub width: Option<u16>,
    /// `,` or `_`.
    pub grouping: Option<char>,
    /// Digits after the point; only with a type from [`DECIMAL_TYPES`].
    pub precision: Option<u16>,
    /// One of [`FORMAT_TYPES`].
    pub kind: Option<char>,
    /// The spec's text, from the character after the `:` to the closing `}`.
    pub span: Span,
}

/// The spec in its canonical spelling, as it reads after the `:`.
impl fmt::Display for FormatSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let flag = |on: bool| on.then_some('0');
        for part in [self.fill, self.align, self.sign, flag(self.zero)]
            .into_iter()
            .flatten()
        {
            write!(f, "{part}")?;
        }
        if let Some(width) = self.width {
            write!(f, "{width}")?;
        }
        if let Some(grouping) = self.grouping {
            write!(f, "{grouping}")?;
        }
        if let Some(precision) = self.precision {
            write!(f, ".{precision}")?;
        }
        if let Some(kind) = self.kind {
            write!(f, "{kind}")?;
        }
        Ok(())
    }
}
