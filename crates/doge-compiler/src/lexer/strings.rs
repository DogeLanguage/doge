use super::*;

/// The text and holes of a string literal, gathered while its body is read.
#[derive(Default)]
pub(super) struct StrBody {
    pub(super) lit: String,
    segments: Vec<StrSegment>,
}

impl StrBody {
    /// A body with no hole is a plain [`TokenKind::Str`].
    pub(super) fn into_kind(mut self) -> TokenKind {
        if self.segments.is_empty() {
            return TokenKind::Str(self.lit);
        }
        if !self.lit.is_empty() {
            self.segments.push(StrSegment::Lit(self.lit));
        }
        TokenKind::StrInterp(self.segments)
    }
}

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
        if chars[start..].starts_with(&multiline::TRIPLE_QUOTE) {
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
        if chars[quote..].starts_with(&multiline::TRIPLE_QUOTE) {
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

    /// Read a string body from `from` into `body`: up to its closing `"` when
    /// `quoted` (returning the quote's index), else to the end of the line (a
    /// multiline string's content line, where a `"` is text). An error that
    /// leaves the rest of the line unreadable comes back as `Err`.
    pub(super) fn read_body(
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
    pub(super) fn cut_string(
        &mut self,
        diag: Diagnostic,
        ln: u32,
        start: usize,
        stop: usize,
    ) -> usize {
        self.report(diag, true);
        self.push(TokenKind::Str(String::new()), self.span(ln, start, stop));
        stop
    }

    /// A string or `{…}` hole still open at the end of its line. When that line
    /// is the last one with any content, the input ended inside it.
    pub(super) fn unfinished(&self, code: Code, span: Span, message: &str) -> Diagnostic {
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
