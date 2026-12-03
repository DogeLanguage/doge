/// A single compile error. The front end stops at the first one (docs/ERRORS.md:
/// "one issue at a time"), so a failed compile yields exactly one `Diagnostic`.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    /// The meme framing line, e.g. `very error. much confuse.`. A more specific
    /// headline is used when one fits (`very tab. much confuse.`).
    pub headline: &'static str,
    /// Path of the source file, shown above the offending line.
    pub path: String,
    /// 1-based line the error points at.
    pub line: u32,
    /// 1-based column the caret sits under.
    pub col: u32,
    /// The offending source line, verbatim (no trailing newline).
    pub source_line: String,
    /// The precise, plain-language explanation printed after the caret.
    pub message: String,
    /// An optional concrete fix, rendered as `such fix: …`.
    pub hint: Option<String>,
}

/// The default meme framing, used unless a more specific headline fits.
pub const DEFAULT_HEADLINE: &str = "very error. much confuse.";

/// Split source into diagnostic lines: one `String` per line, each stripped of a
/// trailing `\r` so caret columns line up on both `\n` and `\r\n` files. Every
/// pass that anchors diagnostics, and every engine that shows the source line of a
/// runtime error, splits its source through this.
pub fn split_source_lines(source: &str) -> Vec<String> {
    source
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect()
}

/// The 1-based source line a diagnostic points at, pulled from a file's
/// already-split lines. A line number past the end falls back to an empty line.
/// The lexer, parser, and checker all anchor diagnostics through this.
pub(crate) fn source_line(lines: &[String], line: u32) -> String {
    lines
        .get((line as usize).saturating_sub(1))
        .cloned()
        .unwrap_or_default()
}

/// How many arguments a callee accepts, as every arity message phrases it: `2 arguments`
/// when exact, `1 or 2 arguments` when one is optional, `1 to 3 arguments` for a wider
/// range, and `at least 1 argument` when a variadic leaves it unbounded. The runtime's
/// arity errors use the same wording (guard `arity_wording_parity`).
pub fn arity_phrase(min: usize, max: Option<usize>) -> String {
    let noun = |count: usize| if count == 1 { "argument" } else { "arguments" };
    match max {
        Some(max) if max == min => format!("{min} {}", noun(min)),
        Some(max) if max == min + 1 => format!("{min} or {max} arguments"),
        Some(max) => format!("{min} to {max} arguments"),
        None => format!("at least {min} {}", noun(min)),
    }
}

impl Diagnostic {
    /// Build a diagnostic with the default headline.
    pub fn new(
        path: impl Into<String>,
        line: u32,
        col: u32,
        source_line: impl Into<String>,
        message: impl Into<String>,
    ) -> Diagnostic {
        Diagnostic {
            headline: DEFAULT_HEADLINE,
            path: path.into(),
            line,
            col,
            source_line: source_line.into(),
            message: message.into(),
            hint: None,
        }
    }

    /// Replace the default headline with a specific meme framing.
    pub fn with_headline(mut self, headline: &'static str) -> Diagnostic {
        self.headline = headline;
        self
    }

    /// Attach a `such fix: …` hint.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Diagnostic {
        self.hint = Some(hint.into());
        self
    }

    /// Render the diagnostic in the exact docs/ERRORS.md shape:
    ///
    /// ```text
    /// very error. much confuse.
    ///
    ///   examples/hello.doge:4
    ///     bark "hello" + 5
    ///                  ^ cannot + a Str and an Int
    ///
    /// such fix: turn the Int into a Str first, e.g. str(5)
    /// ```
    ///
    /// The code line is indented four spaces; the caret sits under `col`
    /// (1-based), so its leading padding is `4 + (col - 1)` spaces.
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(self.headline);
        out.push_str("\n\n");

        out.push_str(&format!("  {}:{}\n", self.path, self.line));

        out.push_str(&format!("    {}\n", self.source_line));

        let caret_pad = 4 + self.col.saturating_sub(1) as usize;
        out.push_str(&" ".repeat(caret_pad));
        out.push_str(&format!("^ {}\n", self.message));

        if let Some(hint) = &self.hint {
            out.push_str(&format!("\nsuch fix: {hint}\n"));
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_matches_design_section_7() {
        // The source line is passed verbatim (top-level, no indentation); render
        // adds the 4-space code indent and places the caret under `+` at col 14.
        let diag = Diagnostic::new(
            "examples/hello.doge",
            4,
            14,
            "bark \"hello\" + 5",
            "cannot + a Str and an Int",
        )
        .with_hint("turn the Int into a Str first, e.g. str(5)");

        let expected = "\
very error. much confuse.

  examples/hello.doge:4
    bark \"hello\" + 5
                 ^ cannot + a Str and an Int

such fix: turn the Int into a Str first, e.g. str(5)
";
        assert_eq!(diag.render(), expected);
    }

    #[test]
    fn arity_phrase_reads_exact_optional_range_and_variadic() {
        assert_eq!(arity_phrase(1, Some(1)), "1 argument");
        assert_eq!(arity_phrase(2, Some(2)), "2 arguments");
        assert_eq!(arity_phrase(1, Some(2)), "1 or 2 arguments");
        assert_eq!(arity_phrase(1, Some(3)), "1 to 3 arguments");
        assert_eq!(arity_phrase(1, None), "at least 1 argument");
        assert_eq!(arity_phrase(0, None), "at least 0 arguments");
    }

    #[test]
    fn render_without_hint_omits_fix_block() {
        let diag = Diagnostic::new("f.doge", 1, 1, "wut", "unexpected");
        let rendered = diag.render();
        assert!(!rendered.contains("such fix:"));
        assert!(rendered.ends_with("^ unexpected\n"));
    }
}
