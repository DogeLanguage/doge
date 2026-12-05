//! Statements written in another language's syntax: `function f(x):`, `let x =
//! 1`, `import math`, `print "hi"`, `try:`, `x++`. A word like `print` is only
//! foreign when the token after it could never follow a doge name, so a user's
//! own `print` function still works. Each error names the doge spelling, with a
//! machine-applicable fix when there is exactly one.

use super::*;

/// Words other languages define a function with.
pub(super) const FUNCTION_WORDS: &[&str] = &["function", "fn", "func", "fun"];
const PRINT_WORDS: &[&str] = &["print", "println", "puts", "echo"];
const RAISE_WORDS: &[&str] = &["raise", "throw"];
const CATCH_WORDS: &[&str] = &["catch", "except", "rescue"];

impl Parser<'_> {
    /// The foreign-syntax error for an expression statement starting at the
    /// cursor, or `Ok` when it reads as doge.
    pub(super) fn foreign_statement(&self) -> Result<(), Diagnostic> {
        let TokenKind::Ident(word) = self.peek() else {
            return Ok(());
        };
        let word = word.as_str();
        let span = self.current_span();
        let next = self.peek_next();
        if let Some(diag) = self.step_operator(word, span) {
            return Err(diag);
        }
        if !starts_value(next) && !matches!(next, TokenKind::Colon | TokenKind::LBrace) {
            return Ok(());
        }
        let foreign = |message: &str| self.diag(codes::FOREIGN_SYNTAX, span, message);
        let swap = |doge: &str, message: &str| {
            foreign(message).with_suggestion(self.lines, span, doge, format!("write {doge}"))
        };
        let third = self.kind_at(2);
        let diag = match word {
            _ if FUNCTION_WORDS.contains(&word) => {
                let diag = foreign("doge defines a function with such");
                match self.function_header(span) {
                    Some((whole, fixed)) => {
                        diag.with_suggestion(self.lines, whole, fixed, "write the such header")
                    }
                    None => diag.with_hint("such greet much name: … wow"),
                }
            }
            "let" | "var" if third == Some(&TokenKind::Eq) => {
                swap("such", "doge declares a variable with such")
            }
            "const" if third == Some(&TokenKind::Eq) => {
                swap("so", "doge declares a constant with so")
            }
            "import" if third == Some(&TokenKind::Newline) => {
                swap("so", "doge imports a module with so")
            }
            "from" | "import" | "require" => foreign("doge imports a whole module with so")
                .with_hint("so name, then use its members as name.member"),
            _ if PRINT_WORDS.contains(&word) && starts_value(next) => {
                swap("bark", "doge prints with bark")
            }
            _ if RAISE_WORDS.contains(&word) && starts_value(next) => {
                if matches!(next, TokenKind::Ident(new) if new == "new") {
                    foreign("doge raises an error with bonk").with_hint("bonk \"what went wrong\"")
                } else {
                    swap("bonk", "doge raises an error with bonk")
                }
            }
            "try" if next == &TokenKind::Colon => {
                let whole = span.to(self.tokens[self.pos + 1].span);
                foreign("doge tries a block with pls").with_suggestion(
                    self.lines,
                    whole,
                    "pls",
                    "write pls, with no colon",
                )
            }
            "try" => foreign("doge tries a block with pls")
                .with_hint("pls, then the block indented on the lines below"),
            _ if CATCH_WORDS.contains(&word) => foreign("doge catches an error with oh no")
                .with_hint("oh no err!, then the handler indented below"),
            "finally" if next == &TokenKind::Colon => {
                let whole = span.to(self.tokens[self.pos + 1].span);
                foreign("doge cleans up after a pls with anyway").with_suggestion(
                    self.lines,
                    whole,
                    "anyway",
                    "write anyway, with no colon",
                )
            }
            "finally" => foreign("doge cleans up after a pls with anyway")
                .with_hint("anyway, then the cleanup indented on the lines below"),
            "elsif" | "elseif" => swap("elif", "doge spells else-if as elif"),
            _ => return self.keyword_typo(word, span, next),
        };
        Err(diag)
    }

    /// `brak "hi"`: a name directly followed by a value, where a misspelt keyword
    /// was meant.
    fn keyword_typo(&self, word: &str, span: Span, next: &TokenKind) -> Result<(), Diagnostic> {
        if !starts_value(next) {
            return Ok(());
        }
        let Some(keyword) = crate::diagnostics::best_match(word, crate::keywords::keyword_names())
        else {
            return Ok(());
        };
        Err(self
            .diag(
                codes::UNEXPECTED_TOKEN,
                span,
                format!("doge does not know the keyword {word}"),
            )
            .with_suggestion(
                self.lines,
                span,
                keyword,
                format!("did you mean {keyword}?"),
            ))
    }

    /// `x++` / `x--` on a line of its own.
    fn step_operator(&self, word: &str, span: Span) -> Option<Diagnostic> {
        let op = self.tokens.get(self.pos + 1)?;
        let again = self.tokens.get(self.pos + 2)?;
        let (doubled, sign) = match op.kind {
            TokenKind::Plus => ("++", "+"),
            TokenKind::Minus => ("--", "-"),
            _ => return None,
        };
        if again.kind != op.kind
            || again.span.start != op.span.end
            || self.kind_at(3) != Some(&TokenKind::Newline)
        {
            return None;
        }
        let whole = span.to(again.span);
        Some(
            self.diag(
                codes::FOREIGN_SYNTAX,
                op.span.to(again.span),
                format!("doge has no {doubled} operator"),
            )
            .with_suggestion(
                self.lines,
                whole,
                format!("{word} {sign}= 1"),
                format!("write {word} {sign}= 1"),
            ),
        )
    }

    /// For `def name(a, b):` (or `function` and friends) at the cursor, the span
    /// of the whole header and its doge spelling, when its parameters are plain
    /// names.
    pub(super) fn function_header(&self, keyword: Span) -> Option<(Span, String)> {
        let Some(TokenKind::Ident(name)) = self.kind_at(1) else {
            return None;
        };
        let (params, colon) = self.plain_names_in_parens(2)?;
        let whole = keyword.to(self.tokens[colon].span);
        let fixed = if params.is_empty() {
            format!("such {name}:")
        } else {
            format!("such {name} much {}:", params.join(", "))
        };
        Some((whole, fixed))
    }

    /// For `class Name:` or `class Name(Parent):` at the cursor, the span of the
    /// whole header and its doge spelling.
    pub(super) fn class_header(&self, keyword: Span) -> Option<(Span, String)> {
        let Some(TokenKind::Ident(name)) = self.kind_at(1) else {
            return None;
        };
        if self.kind_at(2) == Some(&TokenKind::Colon) {
            return Some((
                keyword.to(self.tokens[self.pos + 2].span),
                format!("many {name}:"),
            ));
        }
        let (parents, colon) = self.plain_names_in_parens(2)?;
        let whole = keyword.to(self.tokens[colon].span);
        match parents.as_slice() {
            [] => Some((whole, format!("many {name}:"))),
            [parent] => Some((whole, format!("many {name} much {parent}:"))),
            _ => None,
        }
    }

    /// `(a, b):` starting `offset` tokens past the cursor: the names and the
    /// index of the colon.
    fn plain_names_in_parens(&self, offset: usize) -> Option<(Vec<String>, usize)> {
        if self.kind_at(offset) != Some(&TokenKind::LParen) {
            return None;
        }
        let mut names = Vec::new();
        let mut at = offset + 1;
        loop {
            match self.kind_at(at)? {
                TokenKind::RParen => break,
                TokenKind::Ident(name) => names.push(name.clone()),
                _ => return None,
            }
            at += 1;
            match self.kind_at(at)? {
                TokenKind::Comma => at += 1,
                TokenKind::RParen => break,
                _ => return None,
            }
        }
        (self.kind_at(at + 1) == Some(&TokenKind::Colon)).then_some((names, self.pos + at + 1))
    }

    fn kind_at(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.pos + offset).map(|token| &token.kind)
    }
}

/// Whether a token begins a value, so it could never directly follow a name.
fn starts_value(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Ident(_)
            | TokenKind::Str(_)
            | TokenKind::StrInterp(_)
            | TokenKind::Int(_)
            | TokenKind::Float(_)
            | TokenKind::True
            | TokenKind::False
            | TokenKind::None
    )
}

impl Parser<'_> {
    /// `diag`, for a token doge did not expect where `expected` belongs, with a
    /// fix when the token reads as a slip with one likely meaning: another
    /// language's `is` or `lambda`, or two values with nothing between them.
    pub(super) fn explain_unexpected(
        &self,
        expected: Option<&TokenKind>,
        diag: Diagnostic,
    ) -> Diagnostic {
        let span = self.current_span();
        let prev = self.pos.checked_sub(1).and_then(|at| self.tokens.get(at));
        if let Some(Token {
            kind: TokenKind::Ident(word),
            span: at,
        }) = prev
        {
            let starts_lambda = starts_value(self.peek()) || self.is(&TokenKind::Colon);
            if word == "lambda" && starts_lambda {
                let message = "doge writes a function value with much: much x: x * 2";
                return diag.with_suggestion(self.lines, *at, "much", message);
            }
        }
        match (self.peek(), expected) {
            (TokenKind::Ident(word), _) if word == "is" => {
                let (whole, doge) = match self.tokens.get(self.pos + 1) {
                    Some(not) if not.kind == TokenKind::Not => (span.to(not.span), "!="),
                    _ => (span, "=="),
                };
                let message = format!("doge compares with {doge}");
                diag.with_suggestion(self.lines, whole, doge, message)
            }
            (TokenKind::Comma, Some(TokenKind::Newline)) => diag.with_hint(self.one_value_hint()),
            (kind, Some(TokenKind::RBrace)) if starts_value(kind) => {
                diag.with_hint("separate the items with a comma, or a key from its value with :")
            }
            (kind, Some(TokenKind::RBracket | TokenKind::RParen)) if starts_value(kind) => {
                match prev {
                    Some(prev) if prev.span.end_line == span.line => {
                        let gap = Span {
                            start: prev.span.end,
                            col: prev.span.end_col,
                            line: prev.span.end_line,
                            ..span
                        };
                        let gap = Span {
                            end: span.start,
                            end_col: span.col,
                            ..gap
                        };
                        diag.with_suggestion(
                            self.lines,
                            gap,
                            ", ",
                            "separate the items with a comma",
                        )
                    }
                    _ => diag.with_hint("separate the items with a comma"),
                }
            }
            (kind, Some(TokenKind::Newline)) if starts_value(kind) => {
                let text =
                    |kind: &TokenKind| matches!(kind, TokenKind::Str(_) | TokenKind::StrInterp(_));
                if prev.is_some_and(|prev| text(&prev.kind)) && text(kind) {
                    diag.with_hint(
                        "doge does not join text written side by side: join it with +, or write one string",
                    )
                } else {
                    diag.with_hint(
                        "two values need an operator between them (+, ==, and, …), or a list around them: [a, b]",
                    )
                }
            }
            _ => diag,
        }
    }

    /// What to write when a `,` follows the one value a statement takes.
    fn one_value_hint(&self) -> &'static str {
        let start = self.tokens[..self.pos]
            .iter()
            .rposition(|t| {
                matches!(
                    t.kind,
                    TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent
                )
            })
            .map_or(0, |at| at + 1);
        match self.tokens.get(start).map(|t| &t.kind) {
            Some(TokenKind::Bark) => {
                "bark prints one value: wrap the values in a list, bark [a, b], or in one string, bark \"{a} {b}\""
            }
            Some(TokenKind::Return) => {
                "return gives back one value: wrap the values in a list, return [a, b]"
            }
            _ => "doge keeps several values in a list: wrap them in [ ]",
        }
    }
}

impl Parser<'_> {
    /// Another language's `*xs` or `**kw` where a call argument belongs.
    pub(super) fn reject_star_spread(&self) -> Result<(), Diagnostic> {
        let diag = || self.unexpected("an argument");
        match self.peek() {
            TokenKind::Star => Err(diag().with_suggestion(
                self.lines,
                self.current_span(),
                "many ",
                "doge spreads a List into a call with many: f(many xs)",
            )),
            TokenKind::StarStar => Err(diag()
                .with_hint("doge has no ** spread: pass each keyword argument by name, f(a = 1)")),
            _ => Ok(()),
        }
    }
}
