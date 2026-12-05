use super::strings::StrBody;
use super::*;

/// A `"""` string whose opening line has been read. Its content lines are read
/// once the closing `"""` shows how much indentation to strip from them.
pub(super) struct OpenMultiline {
    raw: bool,
    /// The opening `"""`, with the `r` of a raw one.
    opening: Span,
    /// The 0-based index of its first content line.
    first_line: usize,
}

pub(super) const TRIPLE_QUOTE: [char; 3] = ['"'; 3];

impl Lexer {
    /// The opening `"""` at `quotes` (`start` is its `r` when `raw`). Nothing may
    /// follow it on its line; the content starts on the next one. Text that does
    /// is reported, and an opening with no `"""` after it on its line still opens
    /// the string, so its body never reads as code.
    pub(super) fn open_multiline(
        &mut self,
        chars: &[char],
        ln: u32,
        start: usize,
        quotes: usize,
        raw: bool,
    ) -> usize {
        let after = quotes + TRIPLE_QUOTE.len();
        let text = chars[after..].iter().position(|c| !c.is_whitespace());
        let open = OpenMultiline {
            raw,
            opening: self.span(ln, start, after),
            first_line: ln as usize,
        };
        if text.is_none() && !self.in_hole {
            self.multiline = Some(open);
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
            None if !self.in_hole => {
                self.report(diag, true);
                self.multiline = Some(open);
                chars.len()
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
}

/// Where a line that closes a multiline string has its `"""`: first, after
/// nothing but indentation.
pub(super) fn closing_quotes(chars: &[char]) -> Option<usize> {
    let at = chars.iter().position(|&c| c != ' ' && c != '\t')?;
    chars[at..].starts_with(&TRIPLE_QUOTE).then_some(at)
}
