//! A line scanner for the TOML subset `Cargo.toml` uses: `[section]`/`[[section]]` headers and
//! `key = value` entries, whose value may span lines inside `[…]`/`{…}`.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub section: String,
    pub key: String,
    pub value: String,
    /// 1-based line of the key.
    pub line: usize,
    pub comment_above: bool,
    pub trailing_comment: bool,
}

pub fn entries(text: &str) -> Vec<Entry> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    let mut section = String::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        let number = i + 1;
        i += 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = line
                .trim_matches(|c| c == '[' || c == ']')
                .trim()
                .to_string();
            continue;
        }
        let Some((key, first)) = line.split_once('=') else {
            continue;
        };
        let (first, comment) = split_comment(first);
        let mut depth = bracket_depth(first);
        let mut value = first.trim().to_string();
        while depth > 0 && i < lines.len() {
            let (part, _) = split_comment(lines[i]);
            depth += bracket_depth(part);
            value.push(' ');
            value.push_str(part.trim());
            i += 1;
        }
        let comment_above = number >= 2 && lines[number - 2].trim().starts_with('#');
        found.push(Entry {
            section: section.clone(),
            key: key.trim().to_string(),
            value,
            line: number,
            comment_above,
            trailing_comment: comment.is_some(),
        });
    }
    found
}

/// Splits `value # comment` at the first `#` outside a quoted string.
fn split_comment(text: &str) -> (&str, Option<&str>) {
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '#' if !in_string => return (&text[..i], Some(&text[i + 1..])),
            _ => {}
        }
    }
    (text, None)
}

fn bracket_depth(text: &str) -> i32 {
    let mut in_string = false;
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '"' => in_string = !in_string,
            '[' | '{' if !in_string => depth += 1,
            ']' | '}' if !in_string => depth -= 1,
            _ => {}
        }
    }
    depth
}

/// The value of `key` in `section`, unquoted.
pub fn get(text: &str, section: &str, key: &str) -> Option<String> {
    entries(text)
        .into_iter()
        .find(|entry| entry.section == section && entry.key == key)
        .map(|entry| unquote(&entry.value).to_string())
}

pub fn unquote(value: &str) -> &str {
    let value = value.trim();
    value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(value)
}

/// The unquoted value of `key` in an inline table like `{ path = "x", version = "1" }`.
pub fn inline_get(table: &str, key: &str) -> Option<String> {
    let inner = table.trim().strip_prefix('{')?.strip_suffix('}')?;
    inner.split(',').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name.trim() == key).then(|| unquote(value).to_string())
    })
}

/// The dependency name an entry declares: the first segment of a dotted key.
pub fn dependency_name(entry: &Entry) -> &str {
    entry.key.split('.').next().unwrap_or_default().trim()
}

/// Whether a section lists dependencies: `[dependencies]`, `[dev-dependencies]`,
/// `[build-dependencies]`, `[workspace.dependencies]`, or their `[target.….*]` forms.
pub fn is_dependency_section(section: &str) -> bool {
    let last = section.rsplit('.').next().unwrap_or_default();
    matches!(
        last,
        "dependencies" | "dev-dependencies" | "build-dependencies"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"[package]
name = "demo" # trailing
version.workspace = true

[dependencies]
# why
regex = "1"
jiff = { version = "0.2", features = [
    "std", # inside
] }
serde = "1" # because

[target.'cfg(unix)'.dev-dependencies]
libc = "0.2"
"#;

    #[test]
    fn entries_track_sections_comments_and_multiline_values() {
        let found = entries(MANIFEST);
        let keys: Vec<(&str, &str, bool, bool)> = found
            .iter()
            .map(|e| {
                (
                    e.section.as_str(),
                    e.key.as_str(),
                    e.comment_above,
                    e.trailing_comment,
                )
            })
            .collect();
        assert_eq!(
            keys,
            vec![
                ("package", "name", false, true),
                ("package", "version.workspace", false, false),
                ("dependencies", "regex", true, false),
                ("dependencies", "jiff", false, false),
                ("dependencies", "serde", false, true),
                ("target.'cfg(unix)'.dev-dependencies", "libc", false, false),
            ]
        );
        assert_eq!(
            found[3].value,
            r#"{ version = "0.2", features = [ "std", ] }"#
        );
        assert_eq!(found[4].line, 11);
    }

    #[test]
    fn get_and_inline_get_unquote() {
        assert_eq!(get(MANIFEST, "package", "name").as_deref(), Some("demo"));
        assert_eq!(
            inline_get(r#"{ path = "crates/x", version = "0.3.6" }"#, "version").as_deref(),
            Some("0.3.6")
        );
    }

    #[test]
    fn dependency_sections_include_target_and_dev_forms() {
        assert!(is_dependency_section("dependencies"));
        assert!(is_dependency_section("workspace.dependencies"));
        assert!(is_dependency_section("target.'cfg(unix)'.dev-dependencies"));
        assert!(!is_dependency_section("package"));
    }
}
