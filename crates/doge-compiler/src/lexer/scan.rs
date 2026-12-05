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
        if end == start + 1 && chars[start] == 'r' && chars.get(end) == Some(&'"') {
            return self.lex_raw_string(chars, ln, start);
        }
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
    /// `foo`). Name characters glued to the literal make it malformed (`9lives`,
    /// `1if`), and a decimal Int may not start with `0` unless it is all zeros
    /// (`010`). A malformed literal is reported and still yields a token.
    pub(super) fn lex_number(&mut self, chars: &[char], ln: u32, start: usize) -> usize {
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
                let diag = self
                    .diag(
                        codes::EXPONENT_WITHOUT_DIGITS,
                        self.span(ln, start, digits_at),
                        format!("`{text}` has an exponent with no digits"),
                    )
                    .with_hint("write digits after the e, like 1e5 or 2.5e-3");
                return self.placeholder_number(diag, ln, start, digits_at);
            }
        }
        if let Some(stop) = self.glued_word(chars, end) {
            let diag = self.malformed(chars, ln, start, stop, NAME_HINT, end);
            return self.placeholder_number(diag, ln, start, stop);
        }

        let span = self.span(ln, start, end);
        let text: String = chars[start..end].iter().filter(|&&c| c != '_').collect();
        if !has_fraction && !has_exponent {
            if text.len() > 1 && text.starts_with('0') && !text.trim_start_matches('0').is_empty() {
                let diag = self.leading_zero(chars, ln, start, end, &text);
                return self.placeholder_number(diag, ln, start, end);
            }
            // `Int` is arbitrary precision and the text is all ASCII digits, so any
            // size parses.
            let value = text
                .parse()
                .expect("compiler bug: a digit run must parse as a BigInt");
            self.push(TokenKind::Int(value), span);
            return end;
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
            let diag = self
                .diag(
                    codes::FLOAT_TOO_BIG,
                    span,
                    format!(
                        "this Float is past the largest Float (about {:.1e})",
                        f64::MAX
                    ),
                )
                .with_hint(hint);
            return self.placeholder_number(diag, ln, start, end);
        }
        self.push(TokenKind::Float(value), span);
        end
    }

    /// `010`: a decimal Int with a leading zero, which C and older Pythons read as
    /// octal. Doge refuses to guess and names both readings.
    fn leading_zero(
        &self,
        chars: &[char],
        ln: u32,
        start: usize,
        end: usize,
        digits: &str,
    ) -> Diagnostic {
        let written: String = chars[start..end].iter().collect();
        let decimal = digits.trim_start_matches('0');
        let octal = if digits.chars().all(|c| c.is_digit(8)) {
            format!("0o{decimal} for an octal number, or ")
        } else {
            String::new()
        };
        self.diag(
            codes::LEADING_ZERO,
            self.span(ln, start, end),
            format!("`{written}` starts with 0, which doge does not read as octal"),
        )
        .with_hint(format!("write {octal}{decimal} for the decimal number"))
    }

    /// Record a malformed literal's error and stand an Int in for it, so the
    /// expression around it still parses. Returns the index past `stop`.
    fn placeholder_number(
        &mut self,
        diag: Diagnostic,
        ln: u32,
        start: usize,
        stop: usize,
    ) -> usize {
        // Letters glued on usually mean a name was intended (`9lives`), so the
        // Int standing in for it may not fit the statement.
        let glued = diag.code == codes::MALFORMED_NUMBER;
        self.report(diag, glued);
        self.push(TokenKind::Int(0.into()), self.span(ln, start, stop));
        stop
    }

    /// An Int written in base 16, 8, or 2 after its `0x`/`0o`/`0b` prefix. A `_`
    /// may also sit right after the prefix (`0x_ff`).
    fn lex_based_int(&mut self, chars: &[char], ln: u32, start: usize, base: Base) -> usize {
        let digits_from = start + 2;
        let first = if chars.get(digits_from) == Some(&'_') {
            digits_from + 1
        } else {
            digits_from
        };
        if !digit_at(chars, first, base.radix) {
            let stop = word_end(chars, start);
            let diag = self.malformed(chars, ln, start, stop, base.hint, stop);
            return self.placeholder_number(diag, ln, start, stop);
        }
        let end = digit_part_end(chars, first, base.radix);
        if let Some(stop) = self.glued_word(chars, end) {
            let diag = self.malformed(chars, ln, start, stop, base.hint, end);
            return self.placeholder_number(diag, ln, start, stop);
        }
        let digits: String = chars[first..end].iter().filter(|&&c| c != '_').collect();
        let value = BigInt::parse_bytes(digits.as_bytes(), base.radix)
            .expect("compiler bug: a based literal's digits must parse in its radix");
        self.push(TokenKind::Int(value), self.span(ln, start, end));
        end
    }

    /// Where a run of name characters glued right after a literal's last digit at
    /// `end` stops, or `None` when nothing is glued on.
    fn glued_word(&self, chars: &[char], end: usize) -> Option<usize> {
        let stop = word_end(chars, end);
        (stop > end).then_some(stop)
    }

    /// `9lives` / `1if` / `0xfg`: the literal at `start` runs on into name
    /// characters up to `stop`; `end` is where its digits stopped. A glued
    /// keyword gets the hint to put a space before it.
    fn malformed(
        &self,
        chars: &[char],
        ln: u32,
        start: usize,
        stop: usize,
        hint: &str,
        end: usize,
    ) -> Diagnostic {
        let text: String = chars[start..stop].iter().collect();
        let glued: String = chars[end..stop].iter().collect();
        let diag = self.diag(
            codes::MALFORMED_NUMBER,
            self.span(ln, start, stop),
            format!("`{text}` is not a number"),
        );
        if end > start && keywords::lookup(&glued).is_some() {
            let number: String = chars[start..end].iter().collect();
            return diag.with_suggestion(
                &self.lines,
                self.span(ln, start, stop),
                format!("{number} {glued}"),
                format!("put a space between {number} and {glued}"),
            );
        }
        if glued.starts_with('_') {
            return diag.with_hint(UNDERSCORE_HINT);
        }
        diag.with_hint(hint)
    }

    /// Lex a single operator or punctuation token. Longer operators are checked
    /// before their shorter prefixes (`**=` before `**` before `*`). `end` bounds
    /// the range being lexed (a line, or a `{…}` hole).
    pub(super) fn lex_operator(&mut self, chars: &[char], ln: u32, i: usize, end: usize) -> usize {
        use crate::ast::BinOp;

        if let Some(next) = self.foreign_operator(chars, ln, i, end) {
            return next;
        }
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
            return i + 3;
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
            return i + 2;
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
                let diag = self
                    .diag(
                        codes::UNKNOWN_CHARACTER,
                        span,
                        format!("'{other}' means nothing to doge here"),
                    )
                    .with_hint(match other {
                        '?' => "doge chooses between two values with if and else: yes if condition else no",
                        _ => "remove it, or check for a typo",
                    });
                self.report(diag, true);
                return i + 1;
            }
        };
        self.push(kind, span);
        i + 1
    }

    /// Another language's operator that doge spells differently (`&&`, `||`,
    /// `===`, `!==`) or never needs (`;`): reported with the doge spelling, then
    /// lexed as what it means, so the rest of the line still parses. Returns the
    /// index past it, or `None` when the operator at `i` is not one of them.
    fn foreign_operator(&mut self, chars: &[char], ln: u32, i: usize, end: usize) -> Option<usize> {
        let at = |k: usize| chars.get(i + k).copied();
        let (len, kind, doge) = match (chars[i], at(1), at(2)) {
            ('=', Some('='), Some('=')) => (3, Some(TokenKind::EqEq), "=="),
            ('!', Some('='), Some('=')) => (3, Some(TokenKind::NotEq), "!="),
            ('&', Some('&'), _) => (2, Some(TokenKind::And), "and"),
            ('|', Some('|'), _) => (2, Some(TokenKind::Or), "or"),
            (';', _, _) => (1, None, ""),
            _ => return None,
        };
        let span = self.span(ln, i, i + len);
        let written: String = chars[i..i + len].iter().collect();
        let Some(kind) = kind else {
            return Some(self.semicolon(chars, i, end, span));
        };
        let spaced = |k: usize| chars.get(k).is_none_or(|c| c.is_whitespace());
        let replacement = format!(
            "{}{doge}{}",
            if i > 0 && !spaced(i - 1) { " " } else { "" },
            if spaced(i + len) { "" } else { " " }
        );
        let diag = self
            .diag(
                codes::FOREIGN_SYNTAX,
                span,
                format!("doge writes {written} as {doge}"),
            )
            .with_suggestion(&self.lines, span, replacement, format!("write {doge}"));
        self.report(diag, false);
        self.push(kind, span);
        Some(i + len)
    }

    /// A `;`: at the end of a line it is dropped; between two statements it
    /// splits them as a line end would.
    fn semicolon(&mut self, chars: &[char], i: usize, end: usize, span: Span) -> usize {
        let trailing = chars[i + 1..end]
            .iter()
            .take_while(|c| **c != '#')
            .all(|c| c.is_whitespace());
        let diag = self.diag(
            codes::FOREIGN_SYNTAX,
            span,
            "doge ends a statement at the line end, not with ;",
        );
        let diag = if trailing {
            diag.with_suggestion(&self.lines, span, "", "remove the ;")
        } else {
            diag.with_hint("put each statement on its own line")
        };
        self.report(diag, false);
        if !trailing && self.bracket_stack.is_empty() && !self.in_hole {
            self.push(TokenKind::Newline, span);
        }
        i + 1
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
