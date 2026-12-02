//! A lexical view of Rust source: enough to tell code from comments and string literals, and
//! production code from test code, without a full parser.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentKind {
    Plain,
    Doc,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineComment {
    pub line: usize,
    pub kind: CommentKind,
    pub own_line: bool,
}

/// A string literal's content, as byte offsets into the scanned text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrLit {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug)]
pub struct Scan {
    /// The text with comments and literal contents blanked to spaces; offsets and newlines kept.
    pub code: String,
    pub literals: Vec<StrLit>,
    pub line_comments: Vec<LineComment>,
}

pub fn scan(text: &str) -> Scan {
    let bytes = text.as_bytes();
    let mut code = bytes.to_vec();
    let mut literals = Vec::new();
    let mut line_comments = Vec::new();
    let mut line = 1;
    let mut line_start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'\n' {
            line += 1;
            line_start = i + 1;
            i += 1;
        } else if bytes[i..].starts_with(b"//") {
            let end = find_from(bytes, i, b'\n');
            let comment = &bytes[i..end];
            let kind = if (comment.starts_with(b"///") && !comment.starts_with(b"////"))
                || comment.starts_with(b"//!")
            {
                CommentKind::Doc
            } else {
                CommentKind::Plain
            };
            let own_line = bytes[line_start..i].iter().all(u8::is_ascii_whitespace);
            line_comments.push(LineComment {
                line,
                kind,
                own_line,
            });
            blank(&mut code, i, end);
            i = end;
        } else if bytes[i..].starts_with(b"/*") {
            let end = block_comment_end(bytes, i);
            line += newlines(&bytes[i..end]);
            blank(&mut code, i, end);
            i = end;
        } else if byte == b'"' {
            let end = quoted_end(bytes, i + 1);
            literals.push(StrLit {
                line,
                start: i + 1,
                end,
            });
            line += newlines(&bytes[i..end]);
            blank(&mut code, i + 1, end);
            i = (end + 1).min(bytes.len());
        } else if let Some(hashes) = raw_string_opening(bytes, i) {
            let start = i + 1 + hashes + 1;
            let end = raw_string_end(bytes, start, hashes);
            literals.push(StrLit { line, start, end });
            line += newlines(&bytes[i..end]);
            blank(&mut code, start, end);
            i = (end + 1 + hashes).min(bytes.len());
        } else if byte == b'\'' {
            match char_literal_end(text, i) {
                Some(end) => {
                    blank(&mut code, i + 1, end);
                    i = end + 1;
                }
                None => i += 1,
            }
        } else {
            i += 1;
        }
    }
    Scan {
        code: String::from_utf8_lossy(&code).into_owned(),
        literals,
        line_comments,
    }
}

fn find_from(bytes: &[u8], from: usize, needle: u8) -> usize {
    bytes[from..]
        .iter()
        .position(|&byte| byte == needle)
        .map_or(bytes.len(), |offset| from + offset)
}

fn newlines(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&byte| byte == b'\n').count()
}

fn blank(code: &mut [u8], start: usize, end: usize) {
    for byte in &mut code[start..end] {
        if *byte != b'\n' {
            *byte = b' ';
        }
    }
}

fn block_comment_end(bytes: &[u8], start: usize) -> usize {
    let mut depth = 0;
    let mut i = start;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if bytes[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    bytes.len()
}

/// The offset of the closing quote of a `"…"` literal whose content starts at `start`.
fn quoted_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return i,
            _ => i += 1,
        }
    }
    bytes.len()
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The number of `#`s when a raw string literal (`r"`, `r#"`, `br#"`) opens at `i`.
fn raw_string_opening(bytes: &[u8], i: usize) -> Option<usize> {
    if bytes[i] != b'r' {
        return None;
    }
    let prefix_start = if i > 0 && bytes[i - 1] == b'b' {
        i - 1
    } else {
        i
    };
    if prefix_start > 0 && is_ident_byte(bytes[prefix_start - 1]) {
        return None;
    }
    let hashes = bytes[i + 1..].iter().take_while(|&&b| b == b'#').count();
    (bytes.get(i + 1 + hashes) == Some(&b'"')).then_some(hashes)
}

fn raw_string_end(bytes: &[u8], start: usize, hashes: usize) -> usize {
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'"'
            && bytes[i + 1..]
                .iter()
                .take(hashes)
                .filter(|&&b| b == b'#')
                .count()
                == hashes
        {
            return i;
        }
        i += 1;
    }
    bytes.len()
}

/// The offset of the closing `'` when a char literal opens at `i`; `None` for a lifetime or label.
fn char_literal_end(text: &str, i: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.get(i + 1) == Some(&b'\\') {
        return bytes
            .get(i + 3..)?
            .iter()
            .position(|&byte| byte == b'\'')
            .map(|offset| i + 3 + offset);
    }
    let width = text.get(i + 1..)?.chars().next()?.len_utf8();
    (bytes.get(i + 1 + width) == Some(&b'\'')).then_some(i + 1 + width)
}

/// 1-based line numbers inside test code: a `#[cfg(test)]` (optionally followed by more attributes)
/// on a `mod name;` declaration or an inline `mod name { … }`, through its closing brace.
pub fn test_lines(text: &str) -> BTreeSet<usize> {
    let code = scan(text).code;
    let lines: Vec<&str> = code.lines().collect();
    let mut test = BTreeSet::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() != "#[cfg(test)]" {
            i += 1;
            continue;
        }
        let mut item = i + 1;
        while item < lines.len() && lines[item].trim_start().starts_with("#[") {
            item += 1;
        }
        let Some(declaration) = lines.get(item).and_then(|line| mod_declaration(line)) else {
            i += 1;
            continue;
        };
        let last = match declaration {
            ModDeclaration::OutOfLine => item,
            ModDeclaration::Inline => {
                let indent = &lines[item][..lines[item].len() - lines[item].trim_start().len()];
                let close = format!("{indent}}}");
                (item + 1..lines.len())
                    .find(|&k| lines[k].trim_end() == close)
                    .unwrap_or(lines.len() - 1)
            }
        };
        test.extend(i + 1..=last + 1);
        i = last + 1;
    }
    test
}

enum ModDeclaration {
    OutOfLine,
    Inline,
}

fn mod_declaration(line: &str) -> Option<ModDeclaration> {
    let mut rest = line.trim();
    if let Some(after_pub) = rest.strip_prefix("pub") {
        rest = after_pub.trim_start();
        if rest.starts_with('(') {
            rest = rest[rest.find(')')? + 1..].trim_start();
        }
    }
    let rest = rest.strip_prefix("mod ")?.trim_start();
    let name_len = rest.bytes().take_while(|&b| is_ident_byte(b)).count();
    match rest[name_len..].trim() {
        ";" => Some(ModDeclaration::OutOfLine),
        "{" => Some(ModDeclaration::Inline),
        _ => None,
    }
}

/// Whether a whole file is test code by location: a `tests.rs` or anything under a `tests/` dir.
pub fn is_test_file(rel: &str) -> bool {
    let mut segments: Vec<&str> = rel.split('/').collect();
    let file = segments.pop().unwrap_or_default();
    file == "tests.rs" || segments.contains(&"tests")
}

pub type NumberedLine<'a> = (usize, &'a str);

/// Splits a file's lines (1-based numbers) into production and test code.
pub fn split_prod_test(text: &str) -> (Vec<NumberedLine<'_>>, Vec<NumberedLine<'_>>) {
    let test = test_lines(text);
    text.lines()
        .enumerate()
        .map(|(index, line)| (index + 1, line))
        .partition(|(number, _)| !test.contains(number))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommentBlock {
    pub first_line: usize,
    pub len: usize,
}

/// Runs of consecutive own-line `//` comments; `///` and `//!` doc comments are not plain.
pub fn plain_comment_blocks(text: &str) -> Vec<CommentBlock> {
    let mut blocks: Vec<CommentBlock> = Vec::new();
    for comment in scan(text).line_comments {
        if comment.kind != CommentKind::Plain || !comment.own_line {
            continue;
        }
        match blocks.last_mut() {
            Some(block) if block.first_line + block.len == comment.line => block.len += 1,
            _ => blocks.push(CommentBlock {
                first_line: comment.line,
                len: 1,
            }),
        }
    }
    blocks
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanickingCall {
    pub line: usize,
    pub call: &'static str,
    /// The raw source of the first string literal inside the call's parentheses.
    pub message: Option<String>,
}

const PANICKING_CALLS: [&str; 5] = [
    ".expect(",
    "unreachable!(",
    "panic!(",
    "todo!(",
    "unimplemented!(",
];

/// Calls that can panic, outside `#[cfg(test)]` modules.
pub fn panicking_calls(text: &str) -> Vec<PanickingCall> {
    let scanned = scan(text);
    let test = test_lines(text);
    let code = scanned.code.as_bytes();
    let mut calls = Vec::new();
    for call in PANICKING_CALLS {
        let mut from = 0;
        while let Some(offset) = scanned.code[from..].find(call) {
            let at = from + offset;
            from = at + call.len();
            if !call.starts_with('.') && at > 0 && is_ident_byte(code[at - 1]) {
                continue;
            }
            let line = line_of(text, at);
            if test.contains(&line) {
                continue;
            }
            let open = at + call.len() - 1;
            let close = matching_paren(code, open);
            let message = scanned
                .literals
                .iter()
                .find(|literal| literal.start > open && literal.start < close)
                .map(|literal| text[literal.start..literal.end].to_string());
            calls.push(PanickingCall {
                line,
                call,
                message,
            });
        }
    }
    calls.sort_by_key(|call| call.line);
    calls
}

fn matching_paren(code: &[u8], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, &byte) in code.iter().enumerate().skip(open) {
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    code.len()
}

pub fn line_of(text: &str, offset: usize) -> usize {
    newlines(&text.as_bytes()[..offset]) + 1
}

/// String literals in production code (outside `#[cfg(test)]` modules), as `(line, raw content)`.
pub fn prod_string_literals(text: &str) -> Vec<NumberedLine<'_>> {
    let test = test_lines(text);
    scan(text)
        .literals
        .into_iter()
        .filter(|literal| !test.contains(&literal.line))
        .map(|literal| (literal.line, &text[literal.start..literal.end]))
        .collect()
}

/// Production code with comments and literal contents blanked: safe to search for identifiers.
pub fn prod_code(text: &str) -> String {
    let test = test_lines(text);
    scan(text)
        .code
        .lines()
        .enumerate()
        .filter(|(index, _)| !test.contains(&(index + 1)))
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The variant names of `pub enum <name>` in a Rust source, in declaration order.
pub fn enum_variants(text: &str, name: &str) -> Vec<String> {
    let code = scan(text).code;
    let Some(start) = code.find(&format!("pub enum {name} {{")) else {
        return Vec::new();
    };
    let body = &code[start..];
    let body = &body[body.find('{').map_or(0, |open| open + 1)..];
    let mut depth = 0usize;
    let mut variants = Vec::new();
    let mut at_item_start = true;
    for (i, c) in body.char_indices() {
        match c {
            '{' | '(' | '[' | '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            '}' if depth == 0 => break,
            '}' => depth -= 1,
            ',' if depth == 0 => at_item_start = true,
            _ if at_item_start && depth == 0 && (c.is_ascii_alphabetic() || c == '_') => {
                let ident: String = body[i..]
                    .chars()
                    .take_while(|&c| c.is_ascii_alphanumeric() || c == '_')
                    .collect();
                variants.push(ident);
                at_item_start = false;
            }
            _ => {}
        }
    }
    variants
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_blanks_comments_and_literal_contents() {
        let scanned = scan("let a = \"x // y\"; // note\nlet b = r#\"q\"#; /* c */ 'z'");
        assert!(!scanned.code.contains("note"));
        assert!(!scanned.code.contains('x'));
        assert!(!scanned.code.contains('q'));
        assert!(!scanned.code.contains('z'));
        assert_eq!(scanned.literals.len(), 2);
        assert_eq!(scanned.literals[1].line, 2);
    }

    #[test]
    fn lifetimes_are_not_char_literals() {
        let scanned = scan("fn f<'a>(x: &'a str) -> char { 'b' }");
        assert!(scanned.code.contains("'a>"));
        assert!(!scanned.code.contains('b'));
    }

    #[test]
    fn an_escaped_quote_char_does_not_open_a_literal() {
        let scanned = scan("let q = '\\''; let s = \"x\";");
        assert_eq!(scanned.literals.len(), 1);
    }

    #[test]
    fn escaped_quotes_stay_inside_the_literal() {
        let text = r#"let s = "a \" b"; let t = "c";"#;
        let scanned = scan(text);
        let contents: Vec<&str> = scanned
            .literals
            .iter()
            .map(|l| &text[l.start..l.end])
            .collect();
        assert_eq!(contents, vec![r#"a \" b"#, "c"]);
    }

    #[test]
    fn inline_and_out_of_line_test_modules_are_test_code() {
        let text = "fn a() {}\n#[cfg(test)]\nmod tests;\nfn b() {}\n#[cfg(test)]\nmod more {\n    fn c() {\n    }\n}\nfn d() {}\n";
        let (prod, test) = split_prod_test(text);
        let prod: Vec<usize> = prod.iter().map(|(n, _)| *n).collect();
        let test: Vec<usize> = test.iter().map(|(n, _)| *n).collect();
        assert_eq!(prod, vec![1, 4, 10]);
        assert_eq!(test, vec![2, 3, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn cfg_test_on_a_non_module_item_stays_production() {
        let (_, test) = split_prod_test("#[cfg(test)]\nfn helper() {}\n");
        assert!(test.is_empty());
    }

    #[test]
    fn test_files_are_known_by_location() {
        assert!(is_test_file("crates/a/src/check/tests.rs"));
        assert!(is_test_file("crates/a/tests/cli.rs"));
        assert!(is_test_file("crates/a/src/codegen/tests/golden.rs"));
        assert!(!is_test_file("crates/a/src/check/stmt.rs"));
    }

    #[test]
    fn comment_blocks_skip_doc_and_trailing_comments() {
        let text = "// a\n// b\n/// doc\n// c\nlet x = 1; // trailing\n// d\n";
        assert_eq!(
            plain_comment_blocks(text),
            vec![
                CommentBlock {
                    first_line: 1,
                    len: 2
                },
                CommentBlock {
                    first_line: 4,
                    len: 1
                },
                CommentBlock {
                    first_line: 6,
                    len: 1
                },
            ]
        );
    }

    #[test]
    fn panicking_calls_carry_their_first_literal_even_on_the_next_line() {
        let text = "fn f() {\n    x.expect(\n        \"compiler bug: y\",\n    );\n    unreachable!();\n    my_panic!(\"no\");\n    panic!(\"{}\", format!(\"z\"));\n}\n#[cfg(test)]\nmod tests {\n    fn t() { todo!() }\n}\n";
        let calls = panicking_calls(text);
        let found: Vec<(usize, &str, Option<&str>)> = calls
            .iter()
            .map(|c| (c.line, c.call, c.message.as_deref()))
            .collect();
        assert_eq!(
            found,
            vec![
                (2, ".expect(", Some("compiler bug: y")),
                (5, "unreachable!(", None),
                (7, "panic!(", Some("{}")),
            ]
        );
    }

    #[test]
    fn panicking_calls_inside_literals_and_comments_are_ignored() {
        assert!(panicking_calls("let s = \"x.expect(\"; // panic!(\"a\")\n").is_empty());
    }

    #[test]
    fn enum_variants_skip_comments_payloads_and_attributes() {
        let text = "/// doc\npub enum Value {\n    /// an int\n    Int(BigInt),\n    List(Rc<RefCell<Vec<Value>>>),\n    #[allow(dead_code)]\n    None,\n    Point { x: i64, y: i64 },\n}\nenum Other { A }\n";
        assert_eq!(
            enum_variants(text, "Value"),
            vec!["Int", "List", "None", "Point"]
        );
        assert!(enum_variants(text, "Missing").is_empty());
    }
}
