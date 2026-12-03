use std::ffi::OsString;
use std::fmt::Write as _;

use unicode_width::UnicodeWidthChar;

use super::{Diagnostic, Severity};
use crate::token::Span;

/// A tab in a shown source line prints as this many spaces, so the caret below
/// it lines up whatever the terminal's tab stops are.
const TAB_SPACES: &str = "    ";

const RED: &str = "\x1b[1;31m";
const YELLOW: &str = "\x1b[1;33m";
const BLUE: &str = "\x1b[1;34m";
const GREEN: &str = "\x1b[1;32m";
const RESET: &str = "\x1b[0m";

/// Whether diagnostics written to a stream should be coloured: never when
/// `NO_COLOR` is set to anything non-empty, always when `CLICOLOR_FORCE` is set
/// to anything but `0`, and otherwise only when the stream is a terminal.
pub fn use_color(stream_is_terminal: bool) -> bool {
    color_choice(
        stream_is_terminal,
        std::env::var_os("NO_COLOR"),
        std::env::var_os("CLICOLOR_FORCE"),
    )
}

fn color_choice(terminal: bool, no_color: Option<OsString>, force: Option<OsString>) -> bool {
    if no_color.is_some_and(|value| !value.is_empty()) {
        return false;
    }
    if force.is_some_and(|value| !value.is_empty() && value != "0") {
        return true;
    }
    terminal
}

/// One underline under a shown source line: the primary caret or a label.
struct Mark<'a> {
    span: Span,
    source_line: &'a str,
    message: &'a str,
    primary: bool,
}

struct Painter {
    color: bool,
}

impl Painter {
    fn paint(&self, style: &str, text: &str) -> String {
        if self.color {
            format!("{style}{text}{RESET}")
        } else {
            text.to_string()
        }
    }
}

impl Diagnostic {
    /// The diagnostic as plain text, the form fixtures and logs compare:
    ///
    /// ```text
    /// very unknown. much name. (error E0301)
    ///
    ///   examples/hello.doge:2:6
    ///   2 | bark nmae
    ///     |      ^^^^ doge does not know the name nmae
    ///
    /// such fix: declare it first: such nmae = …
    /// ```
    pub fn render(&self) -> String {
        self.render_styled(false)
    }

    /// [`Self::render`], with ANSI colour on the headline, the underlines and
    /// their messages, and the fix hint when `color` is set (see [`use_color`]).
    pub fn render_styled(&self, color: bool) -> String {
        let painter = Painter { color };
        let accent = match self.severity() {
            Severity::Error => RED,
            Severity::Warning => YELLOW,
        };
        let mut out = String::new();
        let headline = format!(
            "{} ({} {})",
            self.headline(),
            self.severity().name(),
            self.code.id
        );
        out.push_str(&painter.paint(accent, &headline));
        out.push_str("\n\n");
        if self.is_file_level() {
            let _ = writeln!(out, "  {}\n  {}", self.path, self.message);
            self.render_hint(&painter, 1, &mut out);
            return out;
        }
        let _ = writeln!(out, "  {}:{}:{}", self.path, self.span.line, self.span.col);

        let mut marks = vec![Mark {
            span: self.span,
            source_line: &self.source_line,
            message: &self.message,
            primary: true,
        }];
        marks.extend(self.labels.iter().map(|label| Mark {
            span: label.span,
            source_line: &label.source_line,
            message: &label.message,
            primary: false,
        }));
        marks.sort_by_key(|mark| (mark.span.line, !mark.primary, mark.span.col));
        let gutter = marks
            .iter()
            .map(|mark| mark.span.line.to_string().len())
            .max()
            .unwrap_or(1);

        let mut shown_line = None;
        for mark in &marks {
            if shown_line != Some(mark.span.line) {
                shown_line = Some(mark.span.line);
                let shown = format!(
                    "  {:>gutter$} | {}",
                    mark.span.line,
                    mark.source_line.replace('\t', TAB_SPACES)
                );
                out.push_str(shown.trim_end());
                out.push('\n');
            }
            let (pad, width) = underline(mark.source_line, mark.span);
            let symbol = if mark.primary { "^" } else { "-" };
            let style = if mark.primary { accent } else { BLUE };
            let marked = format!("{} {}", symbol.repeat(width), mark.message);
            let _ = writeln!(
                out,
                "  {:gutter$} | {}{}",
                "",
                " ".repeat(pad),
                painter.paint(style, &marked)
            );
        }

        self.render_hint(&painter, gutter, &mut out);
        out
    }

    /// The `such fix:` line, then, for a one-line suggestion that inserts or
    /// replaces text, its line as it reads with the fix applied, the new text
    /// marked with `~`.
    fn render_hint(&self, painter: &Painter, gutter: usize, out: &mut String) {
        let Some(hint) = &self.hint else {
            return;
        };
        let _ = writeln!(out, "\n{} {hint}", painter.paint(GREEN, "such fix:"));
        let Some(fix) = &self.suggestion else {
            return;
        };
        if fix.span.line != fix.span.end_line || fix.replacement.is_empty() {
            return;
        }
        let chars: Vec<char> = fix.source_line.chars().collect();
        let start = (fix.span.col as usize).saturating_sub(1).min(chars.len());
        let end = (fix.span.end_col as usize)
            .saturating_sub(1)
            .clamp(start, chars.len());
        let before: String = chars[..start].iter().collect();
        let after: String = chars[end..].iter().collect();
        let fixed = format!("{before}{}{after}", fix.replacement);
        let gutter = gutter.max(fix.span.line.to_string().len());
        let shown = format!(
            "  {:>gutter$} | {}",
            fix.span.line,
            fixed.replace('\t', TAB_SPACES)
        );
        out.push_str(shown.trim_end());
        out.push('\n');
        let inserted = fix.replacement.chars().count();
        let (pad, width) = underline(
            &fixed,
            Span::on_line(fix.span.line, start + 1, 0, inserted, 0),
        );
        let _ = writeln!(
            out,
            "  {:gutter$} | {}{}",
            "",
            " ".repeat(pad),
            painter.paint(GREEN, &"~".repeat(width))
        );
    }

    /// A diagnostic about a whole file, such as one doge could not read, points at
    /// no line: its span is the default, line 0.
    pub fn is_file_level(&self) -> bool {
        self.span.line == 0
    }

    /// The diagnostic as one line of JSON (RFC 8259), the form `doge check
    /// --format json` prints. Lines and columns are 1-based, columns counting
    /// characters; each `offset` is a byte offset into the file.
    pub fn to_json(&self) -> String {
        let labels: Vec<String> = self
            .labels
            .iter()
            .map(|label| {
                format!(
                    "{{\"message\":{},\"range\":{}}}",
                    json_string(&label.message),
                    json_range(label.span)
                )
            })
            .collect();
        let suggestion = self.suggestion.as_ref().map_or("null".to_string(), |fix| {
            format!(
                "{{\"message\":{},\"range\":{},\"replacement\":{}}}",
                json_string(&fix.message),
                json_range(fix.span),
                json_string(&fix.replacement)
            )
        });
        format!(
            "{{\"code\":{},\"severity\":{},\"headline\":{},\"message\":{},\"hint\":{},\"file\":{},\"range\":{},\"labels\":[{}],\"suggestion\":{}}}",
            json_string(self.code.id),
            json_string(self.severity().name()),
            json_string(self.headline()),
            json_string(&self.message),
            self.hint.as_deref().map_or("null".to_string(), json_string),
            json_string(&self.path),
            if self.is_file_level() {
                "null".to_string()
            } else {
                json_range(self.span)
            },
            labels.join(","),
            suggestion
        )
    }
}

/// A source line in a diagnostic's layout, for a runtime failure that knows its
/// line but not its column: `path:line`, the line, and a caret under all of its
/// content, coloured when `color` is set.
pub fn render_source_line(path: &str, source: &str, line: u32, color: bool) -> String {
    let lines = super::split_source_lines(source);
    let shown = super::source_line(&lines, line);
    let (pad, width) = underline(&shown, super::line_span(source, line));
    let gutter = line.to_string().len();
    let numbered = format!("  {line} | {}", shown.replace('\t', TAB_SPACES));
    format!(
        "  {path}:{line}\n{}\n  {:gutter$} | {}{}\n",
        numbered.trim_end(),
        "",
        " ".repeat(pad),
        Painter { color }.paint(RED, &"^".repeat(width))
    )
}

/// The display columns before `span` on its line and the width of its underline:
/// at least one column, and only to the end of the line when the span runs on.
/// Wide characters (CJK, emoji) count two columns and a tab counts four.
fn underline(source_line: &str, span: Span) -> (usize, usize) {
    let start = (span.col as usize).saturating_sub(1);
    let chars: Vec<char> = source_line.chars().collect();
    let start = start.min(chars.len());
    let end = if span.end_line == span.line {
        (span.end_col as usize)
            .saturating_sub(1)
            .clamp(start, chars.len())
    } else {
        chars.len()
    };
    let width = |range: &[char]| -> usize {
        range
            .iter()
            .map(|&c| {
                if c == '\t' {
                    TAB_SPACES.len()
                } else {
                    c.width().unwrap_or(0)
                }
            })
            .sum()
    };
    (width(&chars[..start]), width(&chars[start..end]).max(1))
}

fn json_range(span: Span) -> String {
    format!(
        "{{\"start\":{{\"line\":{},\"column\":{},\"offset\":{}}},\"end\":{{\"line\":{},\"column\":{},\"offset\":{}}}}}",
        span.line, span.col, span.start, span.end_line, span.end_col, span.end
    )
}

fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(value: &str) -> Option<OsString> {
        Some(OsString::from(value))
    }

    #[test]
    fn color_follows_the_terminal_unless_an_env_var_decides() {
        assert!(color_choice(true, None, None));
        assert!(!color_choice(false, None, None));
        assert!(!color_choice(true, os("1"), None));
        assert!(color_choice(true, os(""), None));
        assert!(color_choice(false, None, os("1")));
        assert!(!color_choice(false, None, os("0")));
        assert!(!color_choice(false, None, os("")));
        assert!(!color_choice(true, os("1"), os("1")));
    }

    #[test]
    fn json_strings_escape_quotes_backslashes_and_controls() {
        assert_eq!(
            json_string("a\"b\\c\nd\u{1}é"),
            "\"a\\\"b\\\\c\\nd\\u0001é\""
        );
    }

    #[test]
    fn wide_characters_shift_the_caret_by_their_display_width() {
        let line = "bark \"🐶🐶\" + nope";
        let span = Span::on_line(1, 13, 0, 4, 4);
        assert_eq!(underline(line, span), (14, 4));
        let cjk = "bark \"犬\" + x";
        assert_eq!(underline(cjk, Span::on_line(1, 11, 0, 1, 1)), (11, 1));
    }

    #[test]
    fn an_empty_or_runaway_span_still_underlines_sensibly() {
        assert_eq!(underline("wow", Span::on_line(1, 4, 0, 0, 0)), (3, 1));
        let mut runaway = Span::on_line(1, 2, 0, 1, 1);
        runaway.end_line = 3;
        assert_eq!(underline("f(a,", runaway), (1, 3));
        assert_eq!(underline("\tx", Span::on_line(1, 2, 0, 1, 1)), (4, 1));
    }
}
