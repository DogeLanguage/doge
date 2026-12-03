use num_bigint::BigInt;

use super::*;

/// A Float literal longer than this many characters is shortened in the hint
/// that quotes it, keeping this many characters from each end.
const QUOTED_LITERAL_CHARS: usize = 40;
const QUOTED_LITERAL_ENDS: usize = 10;

const UNDERSCORE_HINT: &str = "put a single _ only between two digits, like 1_000_000";
const NAME_HINT: &str =
    "start a name with a letter or _ (like lives9), or put a space after the number";

impl Lexer {
    /// Lex an identifier or keyword starting at `start`; also fuses `oh no`.
    /// Returns the index just past the consumed token.
    pub(super) fn lex_word(&mut self, chars: &[char], ln: u32, start: usize) -> usize {
        let end = word_end(chars, start);
        let word: String = chars[start..end].iter().collect();

        // `oh no` fusion: after reading `oh`, peek the next word on this line.
        if word == "oh" {
            let mut j = end;
            while j < chars.len() && chars[j] == ' ' {
                j += 1;
            }
            let k = word_end(chars, j);
            let next: String = chars[j..k].iter().collect();
            if next == "no" {
                self.push(TokenKind::OhNo, self.span(ln, start, k));
                return k;
            }
            // Otherwise `oh` is an ordinary identifier; leave the peeked word.
        }

        let span = self.span(ln, start, end);
        match keywords::lookup(&word) {
            Some(kind) => self.push(kind, span),
            None => self.push(TokenKind::Ident(word), span),
        }
        end
    }

    /// A number literal (docs/GRAMMAR.md): `0x`/`0o`/`0b` and a run of digits in
    /// that base, or decimal digits with an optional fraction and exponent, either
    /// of which makes it a Float. A single `_` may sit between two digits. A `.`
    /// is a decimal point only when a digit follows it (`1.foo` is `1`, `.`,
    /// `foo`). Letters glued to the literal make it malformed (`9lives`) unless
    /// they spell a keyword (`1else` is `1`, `else`).
    pub(super) fn lex_number(
        &mut self,
        chars: &[char],
        ln: u32,
        start: usize,
    ) -> Result<usize, Diagnostic> {
        if let Some(base) = Base::at(chars, start) {
            return self.lex_based_int(chars, ln, start, base);
        }
        let mut end = digit_part_end(chars, start, 10);
        let has_fraction = chars.get(end) == Some(&'.') && digit_at(chars, end + 1, 10);
        if has_fraction {
            end = digit_part_end(chars, end + 1, 10);
        }
        let mut has_exponent = false;
        if matches!(chars.get(end), Some('e' | 'E')) {
            let signed = matches!(chars.get(end + 1), Some('+' | '-'));
            let digits_at = end + 1 + usize::from(signed);
            if digit_at(chars, digits_at, 10) {
                end = digit_part_end(chars, digits_at, 10);
                has_exponent = true;
            } else if word_end(chars, end) == end + 1 {
                let text: String = chars[start..digits_at].iter().collect();
                return Err(self
                    .diag(
                        codes::EXPONENT_WITHOUT_DIGITS,
                        self.span(ln, start, digits_at),
                        format!("`{text}` has an exponent with no digits"),
                    )
                    .with_hint("write digits after the e, like 1e5 or 2.5e-3"));
            }
        }
        self.reject_glued_word(chars, ln, start, end, NAME_HINT)?;

        let span = self.span(ln, start, end);
        let text: String = chars[start..end].iter().filter(|&&c| c != '_').collect();
        if !has_fraction && !has_exponent {
            // `Int` is arbitrary precision and the text is all ASCII digits, so any
            // size parses.
            let value = text
                .parse()
                .expect("compiler bug: a digit run must parse as a BigInt");
            self.push(TokenKind::Int(value), span);
            return Ok(end);
        }

        let value: f64 = text
            .parse()
            .expect("compiler bug: a Float literal's digits must parse as f64");
        if value.is_infinite() {
            let hint = if has_exponent {
                quoted_decimal_hint(&text)
            } else {
                "drop the fraction for an exact Int, or write dec(\"...\") for an exact Decimal"
                    .to_string()
            };
            return Err(self
                .diag(
                    codes::FLOAT_TOO_BIG,
                    span,
                    format!(
                        "this Float is past the largest Float (about {:.1e})",
                        f64::MAX
                    ),
                )
                .with_hint(hint));
        }
        self.push(TokenKind::Float(value), span);
        Ok(end)
    }

    /// An Int written in base 16, 8, or 2 after its `0x`/`0o`/`0b` prefix. A `_`
    /// may also sit right after the prefix (`0x_ff`).
    fn lex_based_int(
        &mut self,
        chars: &[char],
        ln: u32,
        start: usize,
        base: Base,
    ) -> Result<usize, Diagnostic> {
        let digits_from = start + 2;
        let first = if chars.get(digits_from) == Some(&'_') {
            digits_from + 1
        } else {
            digits_from
        };
        if !digit_at(chars, first, base.radix) {
            let stop = word_end(chars, start);
            return Err(self.malformed(chars, ln, start, stop, base.hint));
        }
        let end = digit_part_end(chars, first, base.radix);
        self.reject_glued_word(chars, ln, start, end, base.hint)?;
        let digits: String = chars[first..end].iter().filter(|&&c| c != '_').collect();
        let value = BigInt::parse_bytes(digits.as_bytes(), base.radix)
            .expect("compiler bug: a based literal's digits must parse in its radix");
        self.push(TokenKind::Int(value), self.span(ln, start, end));
        Ok(end)
    }

    /// Name characters right after a literal's last digit make the whole run one
    /// malformed literal, unless they spell a keyword (`1if`, `1else`).
    fn reject_glued_word(
        &self,
        chars: &[char],
        ln: u32,
        start: usize,
        end: usize,
        hint: &str,
    ) -> Result<(), Diagnostic> {
        let stop = word_end(chars, end);
        if stop == end {
            return Ok(());
        }
        let word: String = chars[end..stop].iter().collect();
        if keywords::lookup(&word).is_some() {
            return Ok(());
        }
        let hint = if word.starts_with('_') {
            UNDERSCORE_HINT
        } else {
            hint
        };
        Err(self.malformed(chars, ln, start, stop, hint))
    }

    fn malformed(
        &self,
        chars: &[char],
        ln: u32,
        start: usize,
        stop: usize,
        hint: &str,
    ) -> Diagnostic {
        let text: String = chars[start..stop].iter().collect();
        self.diag(
            codes::MALFORMED_NUMBER,
            self.span(ln, start, stop),
            format!("`{text}` is not a number"),
        )
        .with_hint(hint)
    }

    /// Lex a single operator or punctuation token. Longer operators are checked
    /// before their shorter prefixes (`**=` before `**` before `*`).
    pub(super) fn lex_operator(
        &mut self,
        chars: &[char],
        ln: u32,
        i: usize,
    ) -> Result<usize, Diagnostic> {
        use crate::ast::BinOp;

        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let third = chars.get(i + 2).copied();

        let three = match (c, next, third) {
            ('*', Some('*'), Some('=')) => Some(BinOp::Pow),
            ('/', Some('/'), Some('=')) => Some(BinOp::FloorDiv),
            ('<', Some('<'), Some('=')) => Some(BinOp::Shl),
            ('>', Some('>'), Some('=')) => Some(BinOp::Shr),
            _ => None,
        };
        if let Some(op) = three {
            self.push(TokenKind::AugAssign(op), self.span(ln, i, i + 3));
            return Ok(i + 3);
        }

        let two = match (c, next) {
            ('*', Some('*')) => Some(TokenKind::StarStar),
            ('/', Some('/')) => Some(TokenKind::SlashSlash),
            ('<', Some('<')) => Some(TokenKind::Shl),
            ('>', Some('>')) => Some(TokenKind::Shr),
            ('=', Some('=')) => Some(TokenKind::EqEq),
            ('!', Some('=')) => Some(TokenKind::NotEq),
            ('<', Some('=')) => Some(TokenKind::LtEq),
            ('>', Some('=')) => Some(TokenKind::GtEq),
            ('+', Some('=')) => Some(TokenKind::AugAssign(BinOp::Add)),
            ('-', Some('=')) => Some(TokenKind::AugAssign(BinOp::Sub)),
            ('*', Some('=')) => Some(TokenKind::AugAssign(BinOp::Mul)),
            ('/', Some('=')) => Some(TokenKind::AugAssign(BinOp::Div)),
            ('%', Some('=')) => Some(TokenKind::AugAssign(BinOp::Rem)),
            ('&', Some('=')) => Some(TokenKind::AugAssign(BinOp::BitAnd)),
            ('|', Some('=')) => Some(TokenKind::AugAssign(BinOp::BitOr)),
            ('^', Some('=')) => Some(TokenKind::AugAssign(BinOp::BitXor)),
            _ => None,
        };
        if let Some(kind) = two {
            self.push(kind, self.span(ln, i, i + 2));
            return Ok(i + 2);
        }

        let span = self.span(ln, i, i + 1);
        let kind = match c {
            '+' => TokenKind::Plus,
            '-' => TokenKind::Minus,
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            '%' => TokenKind::Percent,
            '&' => TokenKind::Amp,
            '|' => TokenKind::Pipe,
            '^' => TokenKind::Caret,
            '~' => TokenKind::Tilde,
            '=' => TokenKind::Eq,
            '!' => TokenKind::Bang,
            '<' => TokenKind::Lt,
            '>' => TokenKind::Gt,
            ':' => TokenKind::Colon,
            ',' => TokenKind::Comma,
            '.' => TokenKind::Dot,
            '(' => {
                self.bracket_stack.push(span);
                TokenKind::LParen
            }
            '[' => {
                self.bracket_stack.push(span);
                TokenKind::LBracket
            }
            '{' => {
                self.bracket_stack.push(span);
                TokenKind::LBrace
            }
            ')' => {
                self.bracket_stack.pop();
                TokenKind::RParen
            }
            ']' => {
                self.bracket_stack.pop();
                TokenKind::RBracket
            }
            '}' => {
                self.bracket_stack.pop();
                TokenKind::RBrace
            }
            other => {
                return Err(self
                    .diag(
                        codes::UNKNOWN_CHARACTER,
                        span,
                        format!("'{other}' means nothing to doge here"),
                    )
                    .with_hint("remove it, or check for a typo"));
            }
        };
        self.push(kind, span);
        Ok(i + 1)
    }
}

/// The base of a `0x`/`0o`/`0b` literal, with the hint naming its digits.
struct Base {
    radix: u32,
    hint: &'static str,
}

impl Base {
    fn at(chars: &[char], start: usize) -> Option<Base> {
        if chars.get(start) != Some(&'0') {
            return None;
        }
        let (radix, hint) = match chars.get(start + 1)? {
            'x' | 'X' => (
                16,
                "a 0x number holds the digits 0 to 9 and a to f, like 0xff",
            ),
            'o' | 'O' => (8, "a 0o number holds the digits 0 to 7, like 0o755"),
            'b' | 'B' => (2, "a 0b number holds the digits 0 and 1, like 0b1010"),
            _ => return None,
        };
        Some(Base { radix, hint })
    }
}

fn digit_at(chars: &[char], at: usize, radix: u32) -> bool {
    chars.get(at).is_some_and(|c| c.is_digit(radix))
}

/// Just past `digit (_? digit)*` starting at the digit at `at`.
fn digit_part_end(chars: &[char], at: usize, radix: u32) -> usize {
    let mut end = at + 1;
    loop {
        if digit_at(chars, end, radix) {
            end += 1;
        } else if chars.get(end) == Some(&'_') && digit_at(chars, end + 1, radix) {
            end += 2;
        } else {
            return end;
        }
    }
}

/// Just past the run of name characters (ASCII letters, digits, `_`) at `at`.
fn word_end(chars: &[char], at: usize) -> usize {
    let mut end = at;
    while chars
        .get(end)
        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
    {
        end += 1;
    }
    end
}

/// The fix for an exponent literal past the Float range. A very long literal is
/// quoted shortened in the middle, with its full length named.
fn quoted_decimal_hint(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= QUOTED_LITERAL_CHARS {
        return format!("write dec(\"{text}\") for an exact Decimal");
    }
    let head: String = chars[..QUOTED_LITERAL_ENDS].iter().collect();
    let tail: String = chars[chars.len() - QUOTED_LITERAL_ENDS..].iter().collect();
    format!(
        "write dec(\"{head}…{tail}\") with all {} characters for an exact Decimal",
        chars.len()
    )
}
