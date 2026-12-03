use super::*;

impl Lexer {
    /// Lex a double-quoted string starting at the opening quote at `start`. A
    /// string with no `{…}` hole becomes a plain [`TokenKind::Str`]; one with at
    /// least one hole becomes a [`TokenKind::StrInterp`] whose holes are lexed
    /// into their own token streams (see [`Self::lex_hole`]).
    pub(super) fn lex_string(&mut self, chars: &[char], ln: u32, start: usize) -> usize {
        let mut i = start + 1; // past opening quote
        let mut lit = String::new();
        let mut segments: Vec<StrSegment> = Vec::new();
        while i < chars.len() {
            let c = chars[i];
            if c == '"' {
                let span = self.span(ln, start, i + 1);
                if segments.is_empty() {
                    self.push(TokenKind::Str(lit), span);
                } else {
                    if !lit.is_empty() {
                        segments.push(StrSegment::Lit(lit));
                    }
                    self.push(TokenKind::StrInterp(segments), span);
                }
                return i + 1;
            }
            if c == '\\' {
                let backslash = i;
                i += 1;
                if i >= chars.len() {
                    break; // dangling backslash → unterminated
                }
                match chars[i] {
                    'n' => lit.push('\n'),
                    't' => lit.push('\t'),
                    'r' => lit.push('\r'),
                    '0' => lit.push('\0'),
                    '"' => lit.push('"'),
                    '\\' => lit.push('\\'),
                    '{' => lit.push('{'),
                    '}' => lit.push('}'),
                    'x' => {
                        match self.lex_hex_escape(chars, ln, backslash) {
                            Ok(ch) => {
                                lit.push(ch);
                                i += 3; // past `x` and the two hex digits
                            }
                            Err(diag) => {
                                self.report(diag, false);
                                i += 1;
                                while i < backslash + 4
                                    && chars.get(i).is_some_and(char::is_ascii_hexdigit)
                                {
                                    i += 1;
                                }
                            }
                        }
                        continue;
                    }
                    'u' => {
                        match self.lex_unicode_escape(chars, ln, backslash) {
                            Ok((ch, consumed)) => {
                                lit.push(ch);
                                i += consumed; // past `u{…}`
                            }
                            Err((diag, stop)) => {
                                self.report(diag, false);
                                i = stop;
                            }
                        }
                        continue;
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
                i += 1;
                continue;
            }
            if c == '{' {
                let content_start = i + 1;
                let Some(content_end) = find_hole_end(chars, i) else {
                    let diag = self
                        .unfinished(
                            codes::UNCLOSED_HOLE,
                            self.span(ln, i, chars.len()),
                            "this {…} interpolation never closes",
                        )
                        .with_hint("add a closing } on this line");
                    return self.cut_string(diag, ln, start, chars.len());
                };
                let hole_span = self.span(ln, i, content_end + 1);
                i = content_end + 1; // past the closing `}`
                if chars[content_start..content_end]
                    .iter()
                    .all(|c| c.is_whitespace())
                {
                    let diag = self
                        .diag(codes::EMPTY_HOLE, hole_span, "this {} has nothing to show")
                        .with_hint("put an expression inside, or write \\{ for a literal brace");
                    self.report(diag, false);
                    continue;
                }
                if self.hole_depth >= crate::parser::MAX_NESTING {
                    let diag = crate::parser::too_deep(&self.path, &self.lines, hole_span);
                    self.report(diag, false);
                    continue;
                }
                if !lit.is_empty() {
                    segments.push(StrSegment::Lit(std::mem::take(&mut lit)));
                }
                let hole = self.lex_hole(chars, ln, content_start, content_end);
                segments.push(StrSegment::Hole(hole));
                continue;
            }
            // A `}` outside a hole is an ordinary character; `\}` reaches the
            // escape arm above.
            lit.push(c);
            i += 1;
        }
        // Reached end of line with no closing quote (a raw newline can't appear
        // inside `chars`, which is a single physical line).
        let diag = self
            .unfinished(
                codes::UNTERMINATED_STRING,
                self.span(ln, start, chars.len()),
                "this string never closes",
            )
            .with_hint("add a closing \" on this line");
        self.cut_string(diag, ln, start, chars.len())
    }

    /// A string the line ended inside: report it and stand an empty string in
    /// for the rest of the line.
    fn cut_string(&mut self, diag: Diagnostic, ln: u32, start: usize, stop: usize) -> usize {
        self.report(diag, true);
        self.push(TokenKind::Str(String::new()), self.span(ln, start, stop));
        stop
    }

    /// A string or `{…}` hole still open at the end of its line. When that line
    /// is the last one with any content, the input ended inside it.
    fn unfinished(&self, code: Code, span: Span, message: &str) -> Diagnostic {
        let diag = self.diag(code, span, message);
        let later_content = self.lines[span.line as usize..]
            .iter()
            .any(|line| !line.trim().is_empty());
        if later_content {
            diag
        } else {
            diag.at_end_of_input()
        }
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

    /// Lex the content of an interpolation hole (`[start, end)`) into its own
    /// token stream, using the same machinery as a normal line so every token
    /// keeps a real source span. The main token buffer and bracket stack are
    /// swapped out and restored around the sub-lex.
    pub(super) fn lex_hole(
        &mut self,
        chars: &[char],
        ln: u32,
        start: usize,
        end: usize,
    ) -> Vec<Token> {
        let saved_tokens = std::mem::take(&mut self.tokens);
        let saved_brackets = std::mem::take(&mut self.bracket_stack);
        let saved_in_hole = std::mem::replace(&mut self.in_hole, true);
        self.hole_depth += 1;
        self.lex_range(chars, ln, start, end);
        self.hole_depth -= 1;
        self.in_hole = saved_in_hole;
        if let Some(&open) = self.bracket_stack.first() {
            let diag = self.unclosed_bracket(open);
            self.report(diag, true);
        }
        self.bracket_stack = saved_brackets;
        std::mem::replace(&mut self.tokens, saved_tokens)
    }
}

/// The index of the `}` that closes the interpolation hole whose `{` is at
/// `open`, or `None` when the line ends first. Scans the rest of the physical
/// line, matching the brackets of a dict literal and stepping over every string
/// inside, holes and escapes included, to any depth: a `}` inside a nested
/// string does not close the hole.
fn find_hole_end(chars: &[char], open: usize) -> Option<usize> {
    #[derive(Clone, Copy)]
    enum Frame {
        Hole { braces: usize },
        Str,
    }
    let mut stack = vec![Frame::Hole { braces: 0 }];
    let mut j = open + 1;
    while j < chars.len() {
        let c = chars[j];
        let top = stack.len() - 1;
        match (stack[top], c) {
            (Frame::Str, '\\') => j += 1,
            (Frame::Str, '"') => {
                stack.pop();
            }
            (Frame::Str, '{') => stack.push(Frame::Hole { braces: 0 }),
            (Frame::Str, _) => {}
            (Frame::Hole { .. }, '"') => stack.push(Frame::Str),
            (Frame::Hole { braces }, '{') => stack[top] = Frame::Hole { braces: braces + 1 },
            (Frame::Hole { braces: 0 }, '}') => {
                stack.pop();
                if stack.is_empty() {
                    return Some(j);
                }
            }
            (Frame::Hole { braces }, '}') => stack[top] = Frame::Hole { braces: braces - 1 },
            (Frame::Hole { .. }, _) => {}
        }
        j += 1;
    }
    None
}
