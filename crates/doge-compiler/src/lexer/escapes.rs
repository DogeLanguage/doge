use super::*;

impl Lexer {
    /// Read the escape whose `\` is at `backslash` into `lit`, returning where
    /// the body goes on.
    pub(super) fn read_escape(
        &mut self,
        chars: &[char],
        ln: u32,
        backslash: usize,
        quoted: bool,
        lit: &mut String,
    ) -> usize {
        let i = backslash + 1;
        let Some(&escaped) = chars.get(i) else {
            if !quoted {
                let diag = self
                    .diag(
                        codes::UNKNOWN_ESCAPE,
                        self.span(ln, backslash, i),
                        "a \\ at the end of a line escapes nothing",
                    )
                    .with_hint("write \\\\ for a backslash");
                self.report(diag, false);
            }
            return i; // a dangling backslash: the string never closes
        };
        match escaped {
            'n' => lit.push('\n'),
            't' => lit.push('\t'),
            'r' => lit.push('\r'),
            '0' => lit.push('\0'),
            '"' => lit.push('"'),
            '\\' => lit.push('\\'),
            '{' => lit.push('{'),
            '}' => lit.push('}'),
            'x' => {
                return match self.lex_hex_escape(chars, ln, backslash) {
                    Ok(ch) => {
                        lit.push(ch);
                        i + 3 // past `x` and the two hex digits
                    }
                    Err(diag) => {
                        self.report(diag, false);
                        let mut stop = i + 1;
                        while stop < backslash + 4
                            && chars.get(stop).is_some_and(char::is_ascii_hexdigit)
                        {
                            stop += 1;
                        }
                        stop
                    }
                };
            }
            'u' => {
                return match self.lex_unicode_escape(chars, ln, backslash) {
                    Ok((ch, consumed)) => {
                        lit.push(ch);
                        i + consumed // past `u{…}`
                    }
                    Err((diag, stop)) => {
                        self.report(diag, false);
                        stop
                    }
                };
            }
            other => {
                let diag = self
                    .diag(
                        codes::UNKNOWN_ESCAPE,
                        self.span(ln, backslash, i + 1),
                        format!("'\\{other}' is not an escape doge knows"),
                    )
                    .with_hint(
                        "known escapes are \\n \\t \\r \\0 \\\" \\\\ \\{ \\} \\xNN and \\u{…}",
                    );
                self.report(diag, false);
            }
        }
        i + 1
    }

    /// Decode a `\xNN` escape: exactly two hex digits naming an ASCII scalar
    /// (0x00–0x7F). `backslash` is the index of its `\`. Higher code points go
    /// through `\u{…}`.
    fn lex_hex_escape(
        &self,
        chars: &[char],
        ln: u32,
        backslash: usize,
    ) -> Result<char, Diagnostic> {
        let x_idx = backslash + 1;
        let bad = |me: &Self| {
            let end = (x_idx + 3).min(chars.len());
            me.diag(
                codes::BAD_HEX_ESCAPE,
                me.span(ln, backslash, end),
                "this \\x escape is not two hex digits 00–7f",
            )
                .with_hint(
                    "an \\x escape wants two hex digits 00–7f, like \\x0d (for higher code points use \\u{…})",
                )
        };
        let (Some(&hi), Some(&lo)) = (chars.get(x_idx + 1), chars.get(x_idx + 2)) else {
            return Err(bad(self));
        };
        let (Some(hi), Some(lo)) = (hi.to_digit(16), lo.to_digit(16)) else {
            return Err(bad(self));
        };
        let value = hi * 16 + lo;
        if value > 0x7f {
            return Err(bad(self));
        }
        Ok(char::from(value as u8))
    }

    /// Decode a `\u{…}` escape: 1–6 hex digits naming a valid Unicode scalar.
    /// `backslash` is the index of its `\`. Returns the char and how many chars
    /// the `u{…}` part occupies, so the caller can advance past the closing `}`.
    fn lex_unicode_escape(
        &self,
        chars: &[char],
        ln: u32,
        backslash: usize,
    ) -> Result<(char, usize), (Diagnostic, usize)> {
        let u_idx = backslash + 1;
        let bad = |me: &Self| {
            let end = chars[u_idx..]
                .iter()
                .position(|&c| c == '}' || c == '"')
                .map_or(chars.len(), |at| {
                    u_idx + at + usize::from(chars[u_idx + at] == '}')
                });
            let diag = me
                .diag(
                    codes::BAD_UNICODE_ESCAPE,
                    me.span(ln, backslash, end),
                    "this \\u{…} escape names no valid character",
                )
                .with_hint(
                    "write \\u{…} with 1–6 hex digits naming a real character, like \\u{1f436}",
                );
            (diag, end)
        };
        if chars.get(u_idx + 1) != Some(&'{') {
            return Err(bad(self));
        }
        let mut j = u_idx + 2;
        let mut digits = String::new();
        while let Some(&c) = chars.get(j) {
            if c == '}' {
                break;
            }
            if !c.is_ascii_hexdigit() {
                return Err(bad(self));
            }
            digits.push(c);
            j += 1;
        }
        if chars.get(j) != Some(&'}') || digits.is_empty() || digits.len() > 6 {
            return Err(bad(self));
        }
        let value = u32::from_str_radix(&digits, 16).map_err(|_| bad(self))?;
        let ch = char::from_u32(value).ok_or_else(|| bad(self))?;
        let consumed = j - u_idx + 1; // `u` through `}` inclusive
        Ok((ch, consumed))
    }
}
