//! Just enough Markdown for the docs guards: headings and their sections, table rows,
//! backticked tokens, and links. Fenced code never counts as a heading, a table, a
//! backticked token, or a link.

use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line<'a> {
    /// 1-based line number.
    pub number: usize,
    pub text: &'a str,
}

/// The lines outside fenced code blocks; the fence lines themselves are dropped.
pub fn prose_lines(text: &str) -> Vec<Line<'_>> {
    let mut fenced = false;
    let mut lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if !fenced {
            lines.push(Line {
                number: index + 1,
                text: line,
            });
        }
    }
    lines
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section<'a> {
    pub level: usize,
    pub title: &'a str,
    /// The heading's 1-based line number.
    pub line: usize,
    /// The prose lines after the heading, up to the next heading of the same or a higher level.
    pub body: Vec<Line<'a>>,
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|&b| b == b'#').count();
    let title = line[level..].strip_prefix(' ')?;
    (1..=6).contains(&level).then(|| (level, title.trim()))
}

/// Every heading with its section, in document order.
pub fn sections(text: &str) -> Vec<Section<'_>> {
    let lines = prose_lines(text);
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let Some((level, title)) = heading(line.text) else {
            continue;
        };
        let body = lines[at + 1..]
            .iter()
            .take_while(|next| heading(next.text).is_none_or(|(next_level, _)| next_level > level))
            .cloned()
            .collect();
        found.push(Section {
            level,
            title,
            line: line.number,
            body,
        });
    }
    found
}

/// The section whose heading title is exactly `title`.
pub fn section<'a>(text: &'a str, title: &str) -> Option<Section<'a>> {
    sections(text).into_iter().find(|s| s.title == title)
}

/// The first section at `level` whose title starts with `prefix`.
pub fn section_starting<'a>(text: &'a str, level: usize, prefix: &str) -> Option<Section<'a>> {
    sections(text)
        .into_iter()
        .find(|s| s.level == level && s.title.starts_with(prefix))
}

/// The section's own lines: its body up to the first subsection heading.
pub fn lead<'a>(section: &Section<'a>) -> Vec<Line<'a>> {
    section
        .body
        .iter()
        .take_while(|line| heading(line.text).is_none())
        .cloned()
        .collect()
}

/// The body lines of a section as one string, for token scans.
pub fn body_text(section: &Section<'_>) -> String {
    section
        .body
        .iter()
        .map(|line| line.text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether a line is a table row (starts with `|`).
pub fn is_table_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

fn is_separator_row(cells: &[String]) -> bool {
    !cells.is_empty()
        && cells
            .iter()
            .all(|cell| !cell.is_empty() && cell.chars().all(|c| c == '-' || c == ':' || c == ' '))
}

/// Splits a table row on unescaped `|`, trims each cell, and unescapes `\|`.
pub fn cells(row: &str) -> Vec<String> {
    let inner = row.trim();
    let inner = inner.strip_prefix('|').unwrap_or(inner);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut found = Vec::new();
    let mut cell = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cell.push('|');
                chars.next();
            }
            '|' => found.push(std::mem::take(&mut cell).trim().to_string()),
            _ => cell.push(c),
        }
    }
    found.push(cell.trim().to_string());
    found
}

/// The data rows of every table in `lines`: header rows and separator rows are skipped.
pub fn table_rows(lines: &[Line<'_>]) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        if !is_table_row(lines[at].text) {
            at += 1;
            continue;
        }
        let header_has_separator = lines
            .get(at + 1)
            .is_some_and(|next| is_table_row(next.text) && is_separator_row(&cells(next.text)));
        if header_has_separator {
            at += 2;
        }
        while at < lines.len() && is_table_row(lines[at].text) {
            rows.push(cells(lines[at].text));
            at += 1;
        }
    }
    rows
}

/// The contents of every single-backtick code span on a line.
pub fn backticked(line: &str) -> Vec<&str> {
    let mut spans = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find('`') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('`') else {
            break;
        };
        if close > 0 {
            spans.push(&after[..close]);
        }
        rest = &after[close + 1..];
    }
    spans
}

/// Every backticked token in the prose of `text`, with its line number.
pub fn backticked_tokens(text: &str) -> Vec<(usize, &str)> {
    prose_lines(text)
        .into_iter()
        .flat_map(|line| {
            backticked(line.text)
                .into_iter()
                .map(move |token| (line.number, token))
        })
        .collect()
}

/// A line with its code spans blanked, so links and words inside them are ignored.
fn without_code_spans(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_span = false;
    for c in line.chars() {
        if c == '`' {
            in_span = !in_span;
            out.push(' ');
        } else {
            out.push(if in_span { ' ' } else { c });
        }
    }
    out
}

/// Every Markdown link or image target `[label](target)` in the prose of `text`, with its line.
pub fn links(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for line in prose_lines(text) {
        let plain = without_code_spans(line.text);
        let mut rest = plain.as_str();
        while let Some(at) = rest.find("](") {
            let after = &rest[at + 2..];
            let Some(close) = after.find(')') else {
                break;
            };
            let target = after[..close].trim();
            let target = target.split_whitespace().next().unwrap_or_default();
            if !target.is_empty() {
                found.push((line.number, target.to_string()));
            }
            rest = &after[close + 1..];
        }
    }
    found
}

/// The member or method a backticked call names: `xs.append(x)` → `append`,
/// `find(needle[, start])` → `find`, `nerd.pi` → `pi`, `len` → `len`.
pub fn call_name(token: &str) -> &str {
    let callee = token.split('(').next().unwrap_or(token).trim();
    callee.rsplit('.').next().unwrap_or(callee).trim()
}

/// A heading's anchor as GitHub renders it: lowercased, spaces to `-`, punctuation dropped.
pub fn slug(title: &str) -> String {
    title
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            _ if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// Every heading anchor in `text`, with GitHub's `-1`, `-2` suffixes for repeated titles.
pub fn anchors(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for section in sections(text) {
        let base = slug(section.title);
        let mut anchor = base.clone();
        let mut repeat = 0;
        while found.contains(&anchor) {
            repeat += 1;
            anchor = format!("{base}-{repeat}");
        }
        found.insert(anchor);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "# Title\n\nintro `a`\n\n## One\n\n| A | B |\n|---|---|\n| `x(1)` | a \\| b |\n\n```\n## not a heading `nope`\n| not | a row |\n```\n\n### One sub\n\nsee [two](OTHER.md#two) and `[skip](me)`\n\n## Two\n\ntext\n";

    #[test]
    fn sections_end_at_the_next_same_or_higher_heading() {
        let found = sections(DOC);
        let titles: Vec<(usize, &str)> = found.iter().map(|s| (s.level, s.title)).collect();
        assert_eq!(
            titles,
            vec![(1, "Title"), (2, "One"), (3, "One sub"), (2, "Two")]
        );
        let one = section(DOC, "One").expect("section One");
        assert!(body_text(&one).contains("[two](OTHER.md#two)"));
        assert!(!body_text(&one).contains("text"));
        assert!(!body_text(&one).contains("not a heading"));
        assert!(lead(&one).iter().all(|line| !line.text.contains("[two]")));
    }

    #[test]
    fn tables_skip_headers_and_split_on_unescaped_pipes() {
        let one = section(DOC, "One").expect("section One");
        assert_eq!(
            table_rows(&one.body),
            vec![vec!["`x(1)`".to_string(), "a | b".to_string()]]
        );
    }

    #[test]
    fn fenced_code_has_no_tokens_or_links() {
        let tokens: Vec<&str> = backticked_tokens(DOC).iter().map(|(_, t)| *t).collect();
        assert_eq!(tokens, vec!["a", "x(1)", "[skip](me)"]);
        let targets: Vec<String> = links(DOC).into_iter().map(|(_, t)| t).collect();
        assert_eq!(targets, vec!["OTHER.md#two".to_string()]);
    }

    #[test]
    fn call_names_strip_receivers_modules_and_arguments() {
        assert_eq!(call_name("xs.append(x)"), "append");
        assert_eq!(call_name("find(needle[, start])"), "find");
        assert_eq!(call_name("nerd.pi"), "pi");
        assert_eq!(call_name("len"), "len");
    }

    #[test]
    fn slugs_match_github_anchors() {
        assert_eq!(
            slug("`pack` — threads and channels"),
            "pack--threads-and-channels"
        );
        assert_eq!(slug("1. Keywords"), "1-keywords");
        let doubled = anchors("## A\n\n## A\n");
        assert!(doubled.contains("a") && doubled.contains("a-1"));
    }
}
