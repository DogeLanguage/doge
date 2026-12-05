use super::*;

/// The text and holes of a string literal, gathered while its body is read.
#[derive(Default)]
struct StrBody {
    lit: String,
    segments: Vec<StrSegment>,
}

impl StrBody {
    /// A body with no hole is a plain [`TokenKind::Str`].
    fn into_kind(mut self) -> TokenKind {
        if self.segments.is_empty() {
            return TokenKind::Str(self.lit);
        }
        if !self.lit.is_empty() {
            self.segments.push(StrSegment::Lit(self.lit));
        }
        TokenKind::StrInterp(self.segments)
    }
}

/// A `"""` string whose opening line has been read. Its content lines are read
/// once the closing `"""` shows how much indentation to strip from them.
pub(super) struct OpenMultiline {
    raw: bool,
    /// The opening `"""`, with the `r` of a raw one.
    opening: Span,
    /// The 0-based index of its first content line.
    first_line: usize,
}

const TRIPLE_QUOTE: [char; 3] = ['"'; 3];

/// Where a hole's expression ends: at its closing `}`, or at the `:` that
/// starts its format spec.
struct HoleEnd {
    colon: Option<usize>,
    close: usize,
}

impl Lexer {
    /// Lex a double-quoted string starting at the opening quote at `start`. A
    /// string with no `{…}` hole becomes a plain [`TokenKind::Str`]; one with at
    /// least one hole becomes a [`TokenKind::StrInterp`] whose holes are lexed
    /// into their own token streams (see [`Self::lex_hole`]). A `"""` opens a
    /// multiline string instead.
    pub(super) fn lex_string(&mut self, chars: &[char], ln: u32, start: usize) -> usize {
        if chars[start..].starts_with(&TRIPLE_QUOTE) {
            return self.open_multiline(chars, ln, start, start, false);
        }
        let mut body = StrBody::default();
        match self.read_body(chars, ln, start + 1, true, &mut body) {
            Ok(close) => {
                self.push(body.into_kind(), self.span(ln, start, close + 1));
                close + 1
            }
            Err(diag) => self.cut_string(diag, ln, start, chars.len()),
        }
    }

    /// A raw string `r"…"` with `start` at its `r`: every character up to the
    /// next `"` is literal, with no escapes and no holes.
    pub(super) fn lex_raw_string(&mut self, chars: &[char], ln: u32, start: usize) -> usize {
        let quote = start + 1;
        if chars[quote..].starts_with(&TRIPLE_QUOTE) {
            return self.open_multiline(chars, ln, start, quote, true);
        }
        match chars[quote + 1..].iter().position(|&c| c == '"') {
            Some(len) => {
                let close = quote + 1 + len;
                let text = chars[quote + 1..close].iter().collect();
                self.push(TokenKind::Str(text), self.span(ln, start, close + 1));
                close + 1
            }
            None => {
                let diag = self
                    .unfinished(
                        codes::UNTERMINATED_STRING,
                        self.span(ln, start, chars.len()),
                        "this raw string never closes",
                    )
                    .with_hint(
                        "add a closing \" on this line (a raw string cannot hold a \", so write that one as a normal string)",
                    );
                self.cut_string(diag, ln, start, chars.len())
            }
        }
    }

    /// The opening `"""` at `quotes` (`start` is its `r` when `raw`). Nothing may
    /// follow it on its line; the content starts on the next one.
    fn open_multiline(
        &mut self,
        chars: &[char],
        ln: u32,
        start: usize,
        quotes: usize,
        raw: bool,
    ) -> usize {
        let after = quotes + TRIPLE_QUOTE.len();
        let text = chars[after..].iter().position(|c| !c.is_whitespace());
        if text.is_none() && !self.in_hole {
            self.multiline = Some(OpenMultiline {
                raw,
                opening: self.span(ln, start, after),
                first_line: ln as usize,
            });
            return chars.len();
        }
        let text = after + text.unwrap_or_default();
        let diag = self
            .diag(
                codes::MULTILINE_CROWDED,
                self.span(ln, text, chars.len()),
                "text after an opening \"\"\" is not allowed",
            )
            .with_hint("start the text on the next line, and close the string with \"\"\" on a line of its own");
        let one_line = (text..chars.len()).find(|&at| chars[at..].starts_with(&TRIPLE_QUOTE));
        match one_line {
            Some(close) => {
                self.report(diag, false);
                let text = chars[after..close].iter().collect();
                let end = close + TRIPLE_QUOTE.len();
                self.push(TokenKind::Str(text), self.span(ln, start, end));
                end
            }
            None => self.cut_string(diag, ln, start, chars.len()),
        }
    }

    /// Finish the open multiline string at the `"""` at `close`, which begins
    /// line `ln`: strip that line's indentation from every content line, read
    /// their escapes and holes, and push the one token. Returns where the code
    /// after the closing `"""` starts.
    pub(super) fn close_multiline(&mut self, open: OpenMultiline, ln: u32, close: usize) -> usize {
        let close_line = ln as usize - 1;
        let indent: Vec<char> = self.lines[close_line].chars().take(close).collect();
        let mut body = StrBody::default();
        for idx in open.first_line..close_line {
            if idx > open.first_line {
                body.lit.push('\n');
            }
            let chars = self.load_line(idx);
            let line_ln = (idx + 1) as u32;
            let from = match chars.iter().position(|c| !c.is_whitespace()) {
                _ if chars.starts_with(&indent) => indent.len(),
                None => continue,
                Some(text) => {
                    let diag = self
                        .diag(
                            codes::MULTILINE_DEDENT,
                            self.span(line_ln, text, chars.len()),
                            "this line is indented less than the closing \"\"\"",
                        )
                        .with_hint("indent it at least as far as the closing \"\"\"");
                    self.report(diag, false);
                    text
                }
            };
            if open.raw {
                body.lit.extend(&chars[from..]);
            } else if let Err(diag) = self.read_body(&chars, line_ln, from, false, &mut body) {
                self.report(diag, true);
            }
        }
        self.load_line(close_line);
        let end = close + TRIPLE_QUOTE.len();
        self.push(body.into_kind(), open.opening.to(self.span(ln, close, end)));
        end
    }

    /// A multiline string still open at the end of the input.
    pub(super) fn unclosed_multiline(&mut self, open: OpenMultiline) {
        let diag = self
            .diag(
                codes::UNTERMINATED_STRING,
                open.opening,
                "this multiline string never closes",
            )
            .with_hint("close it with \"\"\" at the start of a line of its own")
            .at_end_of_input();
        self.report(diag, true);
        self.push(TokenKind::Str(String::new()), open.opening);
    }

    /// Read a string body from `from` into `body`: up to its closing `"` when
    /// `quoted` (returning the quote's index), else to the end of the line (a
    /// multiline string's content line, where a `"` is text). An error that
    /// leaves the rest of the line unreadable comes back as `Err`.
    fn read_body(
        &mut self,
        chars: &[char],
        ln: u32,
        from: usize,
        quoted: bool,
        body: &mut StrBody,
    ) -> Result<usize, Diagnostic> {
        let mut i = from;
        while i < chars.len() {
            let c = chars[i];
            if c == '"' && quoted {
                return Ok(i);
            }
            if c == '\\' {
                i = self.read_escape(chars, ln, i, quoted, &mut body.lit);
                continue;
            }
            if c == '{' {
                i = self.read_hole(chars, ln, i, body)?;
                continue;
            }
            // A `}` outside a hole is an ordinary character; `\}` reaches the
            // escape arm above.
            body.lit.push(c);
            i += 1;
        }
        if !quoted {
            return Ok(chars.len());
        }
        // Reached end of line with no closing quote (a raw newline can't appear
        // inside `chars`, which is a single physical line).
        Err(self
            .unfinished(
                codes::UNTERMINATED_STRING,
                self.span(ln, from - 1, chars.len()),
                "this string never closes",
            )
            .with_hint("add a closing \" on this line"))
    }

    /// Read the escape whose `\` is at `backslash` into `lit`, returning where
    /// the body goes on.
    fn read_escape(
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

    /// Read the hole whose `{` is at `open` into `body`, returning the index
    /// past its closing `}`. A hole the line ends inside is an `Err`.
    fn read_hole(
        &mut self,
        chars: &[char],
        ln: u32,
        open: usize,
        body: &mut StrBody,
    ) -> Result<usize, Diagnostic> {
        let content_start = open + 1;
        let Some(HoleEnd { colon, close }) = find_hole_end(chars, open) else {
            return Err(self
                .unfinished(
                    codes::UNCLOSED_HOLE,
                    self.span(ln, open, chars.len()),
                    "this {…} interpolation never closes",
                )
                .with_hint("add a closing } on this line"));
        };
        let content_end = colon.unwrap_or(close);
        let hole_span = self.span(ln, open, close + 1);
        if chars[content_start..content_end]
            .iter()
            .all(|c| c.is_whitespace())
        {
            let diag = self
                .diag(codes::EMPTY_HOLE, hole_span, "this {} has nothing to show")
                .with_hint("put an expression inside, or write \\{ for a literal brace");
            self.report(diag, false);
            return Ok(close + 1);
        }
        if self.hole_depth >= crate::parser::MAX_NESTING {
            let diag = crate::parser::too_deep(&self.path, &self.lines, hole_span);
            self.report(diag, false);
            return Ok(close + 1);
        }
        if !body.lit.is_empty() {
            body.segments
                .push(StrSegment::Lit(std::mem::take(&mut body.lit)));
        }
        let spec = colon.and_then(|colon| self.lex_spec(chars, ln, colon, close));
        let tokens = self.lex_hole(chars, ln, content_start, content_end);
        body.segments.push(StrSegment::Hole { tokens, spec });
        Ok(close + 1)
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

/// Where the interpolation hole whose `{` is at `open` ends, or `None` when the
/// line ends first. Scans the rest of the physical line, matching the brackets
/// of a dict literal and stepping over every string inside, holes, specs, and
/// escapes included, to any depth: a `}` inside a nested string does not close
/// the hole. The first `:` outside every bracket and nested string starts the
/// hole's format spec, which is plain text up to the closing `}`.
fn find_hole_end(chars: &[char], open: usize) -> Option<HoleEnd> {
    #[derive(Clone, Copy)]
    enum Frame {
        Hole { braces: usize, brackets: usize },
        Spec { braces: usize },
        Str,
    }
    let mut stack = vec![Frame::Hole {
        braces: 0,
        brackets: 0,
    }];
    let mut colon = None;
    let mut j = open + 1;
    while j < chars.len() {
        let c = chars[j];
        let top = stack.len() - 1;
        match (stack[top], c) {
            (Frame::Str, '\\') => j += 1,
            (Frame::Str, '"') => {
                stack.pop();
            }
            (Frame::Str, '{') => stack.push(Frame::Hole {
                braces: 0,
                brackets: 0,
            }),
            (Frame::Hole { .. }, '"') => stack.push(Frame::Str),
            (Frame::Hole { braces, brackets }, '(' | '[') => {
                stack[top] = Frame::Hole {
                    braces,
                    brackets: brackets + 1,
                }
            }
            (Frame::Hole { braces, brackets }, ')' | ']') => {
                stack[top] = Frame::Hole {
                    braces,
                    brackets: brackets.saturating_sub(1),
                }
            }
            (Frame::Hole { braces, brackets }, '{') => {
                stack[top] = Frame::Hole {
                    braces: braces + 1,
                    brackets,
                }
            }
            (
                Frame::Hole {
                    braces: 0,
                    brackets: 0,
                },
                ':',
            ) => {
                if top == 0 {
                    colon = Some(j);
                }
                stack[top] = Frame::Spec { braces: 0 };
            }
            (Frame::Hole { braces: 0, .. } | Frame::Spec { braces: 0 }, '}') => {
                stack.pop();
                if stack.is_empty() {
                    return Some(HoleEnd { colon, close: j });
                }
            }
            (Frame::Hole { braces, brackets }, '}') => {
                stack[top] = Frame::Hole {
                    braces: braces - 1,
                    brackets,
                }
            }
            (Frame::Spec { braces }, '{') => stack[top] = Frame::Spec { braces: braces + 1 },
            (Frame::Spec { braces }, '}') => stack[top] = Frame::Spec { braces: braces - 1 },
            (Frame::Str | Frame::Hole { .. } | Frame::Spec { .. }, _) => {}
        }
        j += 1;
    }
    None
}
