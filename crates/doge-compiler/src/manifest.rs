//! `doge.toml` is a small, strict subset of TOML (`[package]`/`[dependencies]`
//! tables, `key = "string"` pairs, inline-table dependency values), so this
//! parser stays hand-written rather than pulling in a TOML crate.

use std::collections::HashSet;

use crate::diagnostics::{codes, line_span, split_source_lines, Code, Diagnostic};
use crate::semver;

pub const MANIFEST_NAME: &str = "doge.toml";

/// The compiler this manifest is checked against; every crate shares one version.
const RUNNING_DOGE: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    /// The package name (also the default binary name for `doge build`).
    pub name: String,
    /// The package version, valid SemVer 2.0.0. Defaults to `0.0.0` when omitted.
    pub version: String,
    /// The `doge` requirement on the compiler version, already checked against the
    /// running compiler.
    pub doge: Option<String>,
    /// The entry script, relative to the project root. Defaults to `main.doge`.
    pub entry: String,
    /// The line that sets `entry`, if one does.
    pub entry_line: Option<u32>,
    /// Declared dependencies, in file order.
    pub dependencies: Vec<Dependency>,
}

/// One `[dependencies]` entry: a local alias bound by `so <alias>` and where its
/// package lives.
#[derive(Debug, Clone, PartialEq)]
pub struct Dependency {
    /// The alias `so <alias>` imports; also the module binding name.
    pub alias: String,
    pub source: DependencySource,
    /// 1-based line in `doge.toml`, so resolution errors point at the right line.
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DependencySource {
    /// A directory relative to the declaring package's root.
    Path(String),
    /// A git repository at a pinned revision or its default branch.
    Git { url: String, rev: GitRev },
}

#[derive(Debug, Clone, PartialEq)]
pub enum GitRev {
    /// No `rev`/`tag`/`branch`: the repository's default branch.
    Default,
    /// A commit sha (`rev = "…"`).
    Rev(String),
    Tag(String),
    Branch(String),
}

impl GitRev {
    /// The git ref to check out, or `None` for the default branch.
    pub fn as_ref_name(&self) -> Option<&str> {
        match self {
            GitRev::Default => None,
            GitRev::Rev(r) | GitRev::Tag(r) | GitRev::Branch(r) => Some(r),
        }
    }
}

enum Section {
    /// Before any `[table]` header.
    None,
    Package,
    Dependencies,
}

/// Parse `doge.toml` source (named `path` for diagnostics) into a [`Manifest`].
pub fn parse(path: &str, source: &str) -> Result<Manifest, Diagnostic> {
    parse_for(path, source, RUNNING_DOGE)
}

/// [`parse`] against an explicit compiler version, so the `doge` check is testable.
fn parse_for(path: &str, source: &str, running: &str) -> Result<Manifest, Diagnostic> {
    let lines = split_source_lines(source);
    let diag = |code: Code, line: u32, message: &str, hint: &str| {
        Diagnostic::at(code, path, &lines, line_span(source, line), message).with_hint(hint)
    };
    let err =
        |line: u32, message: &str, hint: &str| diag(codes::MANIFEST_INVALID, line, message, hint);

    let mut section = Section::None;
    let mut name: Option<(String, u32)> = None;
    let mut version: Option<String> = None;
    let mut entry: Option<(String, u32)> = None;
    let mut doge: Option<String> = None;
    let mut dependencies: Vec<Dependency> = Vec::new();
    let mut seen_sections = HashSet::new();
    let mut seen_keys = HashSet::new();

    for (index, raw) in lines.iter().enumerate() {
        let line_no = (index + 1) as u32;
        let text = strip_comment(raw).trim();
        if text.is_empty() {
            continue;
        }

        if let Some(header) = text.strip_prefix('[') {
            let header = header.strip_suffix(']').ok_or_else(|| {
                err(
                    line_no,
                    "a section header needs a closing ]",
                    "write [package] or [dependencies]",
                )
            })?;
            let header = header.trim();
            section = match header {
                "package" => Section::Package,
                "dependencies" => Section::Dependencies,
                other => {
                    return Err(err(
                        line_no,
                        &format!("doge does not know the section [{other}]"),
                        "manifests have [package] and [dependencies]",
                    ))
                }
            };
            if !seen_sections.insert(header.to_string()) {
                return Err(err(
                    line_no,
                    &format!("[{header}] appears twice"),
                    "merge the two sections into one",
                ));
            }
            continue;
        }

        let (key, value) = split_key_value(text).ok_or_else(|| {
            err(
                line_no,
                "expected a key = value line",
                "write name = \"my_app\" under [package]",
            )
        })?;

        if !matches!(section, Section::None) && !seen_keys.insert((section.name(), key)) {
            return Err(err(
                line_no,
                &format!("{key} is set twice in [{}]", section.name()),
                "keep one of the two lines",
            ));
        }

        match section {
            Section::None => {
                return Err(err(
                    line_no,
                    "this line is not under a [section]",
                    "start the file with [package]",
                ))
            }
            Section::Package => {
                let string = parse_string(value).ok_or_else(|| {
                    err(
                        line_no,
                        &format!("{key} must be a quoted string"),
                        "quote the value, e.g. name = \"my_app\"",
                    )
                })?;
                match key {
                    "name" => {
                        check_package_name(&string).map_err(|why| {
                            err(line_no, &why, "rename it, e.g. name = \"my_app\"")
                        })?;
                        name = Some((string, line_no));
                    }
                    "version" => {
                        semver::parse_version(&string).map_err(|why| {
                            err(
                                line_no,
                                &format!("version {string:?} is not a SemVer version: {why}"),
                                "write MAJOR.MINOR.PATCH, e.g. version = \"0.1.0\"",
                            )
                        })?;
                        version = Some(string);
                    }
                    "entry" => {
                        check_entry(&string).map_err(|why| {
                            err(
                                line_no,
                                &why,
                                "write a path relative to the project root with /, e.g. entry = \"src/main.doge\"",
                            )
                        })?;
                        entry = Some((string, line_no));
                    }
                    "doge" => {
                        check_doge(&string, running)
                            .map_err(|(code, why, hint)| diag(code, line_no, &why, &hint))?;
                        doge = Some(string);
                    }
                    other => {
                        return Err(err(
                            line_no,
                            &format!("[package] has no key named {other}"),
                            "known keys: name, version, entry, doge",
                        ))
                    }
                }
            }
            Section::Dependencies => {
                check_alias(key).map_err(|why| {
                    err(
                        line_no,
                        &why,
                        "name the dependency like a variable, e.g. greet_lib = { … }",
                    )
                })?;
                let source = parse_dependency(value, line_no, &err)?;
                dependencies.push(Dependency {
                    alias: key.to_string(),
                    source,
                    line: line_no,
                });
            }
        }
    }

    let (name, _) = name.ok_or_else(|| {
        Diagnostic::at(
            codes::MANIFEST_INVALID,
            path,
            &lines,
            line_span(source, 1),
            "a manifest needs a package name",
        )
        .with_hint("add [package] with name = \"my_app\"")
    })?;

    Ok(Manifest {
        name,
        version: version.unwrap_or_else(|| "0.0.0".to_string()),
        entry_line: entry.as_ref().map(|(_, line)| *line),
        entry: entry.map_or_else(|| "main.doge".to_string(), |(entry, _)| entry),
        doge,
        dependencies,
    })
}

impl Section {
    fn name(&self) -> &'static str {
        match self {
            Section::None => "",
            Section::Package => "package",
            Section::Dependencies => "dependencies",
        }
    }
}

/// The rule `doge new` enforces: a leading ASCII letter, then letters, digits, `-`,
/// and `_`. So a name can never be a path (`doge build` writes `./<name>`) or look
/// like a command-line flag.
pub fn check_package_name(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let starts_with_letter = chars.next().is_some_and(|c| c.is_ascii_alphabetic());
    if starts_with_letter && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Ok(());
    }
    Err(format!(
        "the package name {name:?} is not valid: it starts with a letter and has only \
         letters, digits, - and _"
    ))
}

/// The entry is a path inside the project, so a package never builds a file
/// outside its own directory (or its git checkout).
fn check_entry(entry: &str) -> Result<(), String> {
    let inside = !entry.is_empty()
        && !entry.contains('\\')
        && std::path::Path::new(entry).components().all(|part| {
            matches!(
                part,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        });
    if inside {
        return Ok(());
    }
    Err(format!(
        "the entry {entry:?} is not a relative path inside the project"
    ))
}

/// An alias is the name `so <alias>` binds, so it must lex as one identifier
/// that no standard library module already claims (that module would win).
fn check_alias(alias: &str) -> Result<(), String> {
    if crate::stdlib::module(alias).is_some() {
        return Err(format!(
            "the dependency name {alias:?} is a standard library module, which so {alias} would import instead"
        ));
    }
    if crate::parser::is_ident(alias) && crate::keywords::lookup(alias).is_none() {
        return Ok(());
    }
    Err(format!(
        "the dependency name {alias:?} is not a Doge name, so so {alias} could not import it"
    ))
}

/// `(code, message, hint)` when the requirement is malformed or `running` does
/// not meet it.
fn check_doge(requirement: &str, running: &str) -> Result<(), (Code, String, String)> {
    let parsed = semver::parse_requirement(requirement).map_err(|why| {
        (
            codes::MANIFEST_INVALID,
            format!("doge = {requirement:?} is not a version requirement: {why}"),
            "write the oldest doge this project needs, e.g. doge = \">=0.3\"".to_string(),
        )
    })?;
    let version = semver::parse_version(running).map_err(|why| {
        (
            codes::MANIFEST_INVALID,
            format!("this doge has an unreadable version {running:?}: {why}"),
            "reinstall doge".to_string(),
        )
    })?;
    if parsed.matches(&version) {
        return Ok(());
    }
    let message = format!("this project needs doge {requirement}, but this is doge {running}");
    if parsed.is_above(&version) {
        return Err((
            codes::DOGE_TOO_OLD,
            message,
            "update doge: cargo install dogelang --locked".to_string(),
        ));
    }
    Err((
        codes::DOGE_TOO_NEW,
        message,
        format!(
            "install a doge that matches {requirement}, or widen the project's doge requirement"
        ),
    ))
}

/// Drop a trailing `# comment` from a line, ignoring `#` inside a quoted string.
fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..i],
            _ => {}
        }
    }
    line
}

/// Split `key = value` on the first top-level `=`, returning the trimmed halves.
fn split_key_value(text: &str) -> Option<(&str, &str)> {
    let eq = text.find('=')?;
    let key = text[..eq].trim();
    let value = text[eq + 1..].trim();
    if key.is_empty() || value.is_empty() {
        return None;
    }
    Some((key, value))
}

/// Parse a double-quoted string. The subset has no escapes, so a value may not
/// contain a `"` (paths and URLs never do).
fn parse_string(raw: &str) -> Option<String> {
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    if inner.contains('"') {
        return None;
    }
    Some(inner.to_string())
}

/// Parse a dependency inline table `{ path = "…" }` or `{ git = "…", tag = "…" }`.
fn parse_dependency(
    value: &str,
    line: u32,
    err: &impl Fn(u32, &str, &str) -> Diagnostic,
) -> Result<DependencySource, Diagnostic> {
    let inner = value
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .ok_or_else(|| {
            err(
                line,
                "a dependency is an inline table",
                "write greet = { path = \"lib/greet\" }",
            )
        })?;

    let mut path = None;
    let mut git = None;
    let mut rev = None;
    let mut tag = None;
    let mut branch = None;

    for pair in inner.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let (key, raw) = split_key_value(pair).ok_or_else(|| {
            err(
                line,
                "each dependency field is key = \"value\"",
                "write path = \"lib/greet\" or git = \"https://…\"",
            )
        })?;
        let string = parse_string(raw).ok_or_else(|| {
            err(
                line,
                &format!("{key} must be a quoted string"),
                "quote the value, e.g. path = \"lib/greet\"",
            )
        })?;
        if key != "path" && string.starts_with('-') {
            return Err(err(
                line,
                &format!("{key} = {string:?} starts with -, which git would read as an option"),
                "write the url or revision without a leading -",
            ));
        }
        let slot = match key {
            "path" => &mut path,
            "git" => &mut git,
            "rev" => &mut rev,
            "tag" => &mut tag,
            "branch" => &mut branch,
            other => {
                return Err(err(
                    line,
                    &format!("a dependency has no field named {other}"),
                    "fields: path, git, rev, tag, branch",
                ))
            }
        };
        if slot.replace(string).is_some() {
            return Err(err(
                line,
                &format!("{key} is set twice in this dependency"),
                "keep one of the two fields",
            ));
        }
    }

    match (path, git) {
        (Some(_), Some(_)) => Err(err(
            line,
            "a dependency is either a path or a git source, not both",
            "keep one of path or git",
        )),
        (Some(path), None) => {
            if rev.is_some() || tag.is_some() || branch.is_some() {
                return Err(err(
                    line,
                    "rev/tag/branch only apply to a git dependency",
                    "drop them, or switch path to git",
                ));
            }
            Ok(DependencySource::Path(path))
        }
        (None, Some(url)) => {
            let rev = git_rev(rev, tag, branch, line, err)?;
            Ok(DependencySource::Git { url, rev })
        }
        (None, None) => Err(err(
            line,
            "a dependency needs a path or a git source",
            "write { path = \"lib/greet\" } or { git = \"https://…\" }",
        )),
    }
}

/// Fold the optional `rev`/`tag`/`branch` fields into one [`GitRev`], rejecting a
/// combination of more than one.
fn git_rev(
    rev: Option<String>,
    tag: Option<String>,
    branch: Option<String>,
    line: u32,
    err: &impl Fn(u32, &str, &str) -> Diagnostic,
) -> Result<GitRev, Diagnostic> {
    let mut chosen = Vec::new();
    if let Some(rev) = rev {
        chosen.push(GitRev::Rev(rev));
    }
    if let Some(tag) = tag {
        chosen.push(GitRev::Tag(tag));
    }
    if let Some(branch) = branch {
        chosen.push(GitRev::Branch(branch));
    }
    match chosen.len() {
        0 => Ok(GitRev::Default),
        1 => Ok(chosen
            .into_iter()
            .next()
            .expect("compiler bug: one git rev")),
        _ => Err(err(
            line,
            "a git dependency pins one of rev, tag, or branch",
            "keep just one of rev/tag/branch",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(source: &str) -> Manifest {
        parse("doge.toml", source).expect("manifest should parse")
    }

    #[test]
    fn parses_package_and_path_dependency() {
        let m = parse_ok(
            "[package]\nname = \"app\"\nversion = \"0.2.0\"\nentry = \"main.doge\"\n\n[dependencies]\ngreet = { path = \"lib/greet\" }\n",
        );
        assert_eq!(m.name, "app");
        assert_eq!(m.version, "0.2.0");
        assert_eq!(m.entry, "main.doge");
        assert_eq!(m.dependencies.len(), 1);
        assert_eq!(m.dependencies[0].alias, "greet");
        assert_eq!(
            m.dependencies[0].source,
            DependencySource::Path("lib/greet".to_string())
        );
        assert_eq!(m.dependencies[0].line, 7);
    }

    #[test]
    fn version_and_entry_have_defaults() {
        let m = parse_ok("[package]\nname = \"app\"\n");
        assert_eq!(m.version, "0.0.0");
        assert_eq!(m.entry, "main.doge");
        assert!(m.dependencies.is_empty());
    }

    #[test]
    fn parses_git_dependency_with_a_tag() {
        let m = parse_ok(
            "[package]\nname = \"app\"\n\n[dependencies]\ncool = { git = \"https://example.com/cool.git\", tag = \"v1.0.0\" }\n",
        );
        assert_eq!(
            m.dependencies[0].source,
            DependencySource::Git {
                url: "https://example.com/cool.git".to_string(),
                rev: GitRev::Tag("v1.0.0".to_string()),
            }
        );
    }

    #[test]
    fn a_bare_git_dependency_uses_the_default_branch() {
        let m = parse_ok(
            "[package]\nname = \"app\"\n\n[dependencies]\ncool = { git = \"https://example.com/cool.git\" }\n",
        );
        match &m.dependencies[0].source {
            DependencySource::Git { rev, .. } => assert_eq!(*rev, GitRev::Default),
            other => panic!("expected a git dep, got {other:?}"),
        }
    }

    #[test]
    fn comments_and_blank_lines_are_ignored() {
        let m = parse_ok("# a manifest\n\n[package]\nname = \"app\" # the name\n");
        assert_eq!(m.name, "app");
    }

    #[test]
    fn a_missing_name_is_an_error() {
        let err = parse("doge.toml", "[package]\nversion = \"1.0.0\"\n").unwrap_err();
        assert_eq!(err.code, codes::MANIFEST_INVALID);
        assert!(err.message.contains("package name"));
    }

    #[test]
    fn path_and_git_together_are_rejected() {
        let err = parse(
            "doge.toml",
            "[package]\nname = \"a\"\n\n[dependencies]\nx = { path = \"p\", git = \"https://g\" }\n",
        )
        .unwrap_err();
        assert!(err.message.contains("not both"));
    }

    #[test]
    fn two_git_revs_are_rejected() {
        let err = parse(
            "doge.toml",
            "[package]\nname = \"a\"\n\n[dependencies]\nx = { git = \"https://g\", tag = \"v1\", branch = \"main\" }\n",
        )
        .unwrap_err();
        assert!(err.message.contains("one of rev"));
    }

    #[test]
    fn an_unknown_section_is_an_error() {
        let err = parse("doge.toml", "[deps]\nx = 1\n").unwrap_err();
        assert!(err.message.contains("[deps]"));
    }

    fn parse_err(source: &str) -> Diagnostic {
        parse("doge.toml", source).expect_err("the manifest should be rejected")
    }

    #[test]
    fn a_name_must_be_one_safe_segment() {
        for name in [
            "../escaped",
            "a/b",
            "a\\b",
            "-x",
            "9lives",
            "",
            "has space",
            "é",
        ] {
            let err = parse_err(&format!("[package]\nname = \"{name}\"\n"));
            assert!(err.message.contains("not valid"), "{name}: {}", err.message);
            assert_eq!(err.span.line, 2);
        }
        for name in ["app", "my-app", "My_App2"] {
            assert_eq!(
                parse_ok(&format!("[package]\nname = \"{name}\"\n")).name,
                name
            );
        }
    }

    #[test]
    fn duplicate_keys_and_sections_are_rejected() {
        let err = parse_err("[package]\nname = \"a\"\nname = \"b\"\n");
        assert!(err.message.contains("name is set twice in [package]"));
        assert_eq!(err.span.line, 3);
        let err = parse_err("[package]\nname = \"a\"\n[package]\nversion = \"1.0.0\"\n");
        assert!(err.message.contains("[package] appears twice"));
        let err = parse_err(
            "[package]\nname = \"a\"\n[dependencies]\nx = { path = \"p\" }\nx = { path = \"q\" }\n",
        );
        assert!(err.message.contains("x is set twice in [dependencies]"));
        let err = parse_err(
            "[package]\nname = \"a\"\n[dependencies]\nx = { path = \"p\", path = \"q\" }\n",
        );
        assert!(err.message.contains("path is set twice"));
    }

    #[test]
    fn the_version_must_be_semver() {
        assert_eq!(
            parse_ok("[package]\nname = \"a\"\nversion = \"1.2.3-rc.1+b5\"\n").version,
            "1.2.3-rc.1+b5"
        );
        let err = parse_err("[package]\nname = \"a\"\nversion = \"1.0\"\n");
        assert!(
            err.message.contains("not a SemVer version"),
            "{}",
            err.message
        );
    }

    #[test]
    fn an_alias_must_be_an_importable_name() {
        for alias in ["my-lib", "9x", "wow", "if"] {
            let err = parse_err(&format!(
                "[package]\nname = \"a\"\n[dependencies]\n{alias} = {{ path = \"p\" }}\n"
            ));
            assert!(
                err.message.contains("not a Doge name"),
                "{alias}: {}",
                err.message
            );
        }
    }

    #[test]
    fn git_values_may_not_look_like_options() {
        for field in [
            "git = \"-uhttps://x\"",
            "git = \"https://x\", tag = \"--upload-pack=x\"",
        ] {
            let err = parse_err(&format!(
                "[package]\nname = \"a\"\n[dependencies]\nx = {{ {field} }}\n"
            ));
            assert!(
                err.message.contains("starts with -"),
                "{field}: {}",
                err.message
            );
        }
    }

    #[test]
    fn the_doge_requirement_is_checked_against_the_running_compiler() {
        let manifest = "[package]\nname = \"a\"\ndoge = \">=0.4\"\n";
        let ok = parse_for("doge.toml", manifest, "0.4.1").expect("0.4.1 meets >=0.4");
        assert_eq!(ok.doge.as_deref(), Some(">=0.4"));
        let err = parse_for("doge.toml", manifest, "0.3.6").expect_err("0.3.6 is too old");
        assert_eq!(err.code, codes::DOGE_TOO_OLD);
        assert_eq!(
            err.message,
            "this project needs doge >=0.4, but this is doge 0.3.6"
        );
        assert_eq!(err.span.line, 3);
        let err = parse_for(
            "doge.toml",
            "[package]\nname = \"a\"\ndoge = \"0.2\"\n",
            "0.3.6",
        )
        .expect_err("0.3.6 is past ^0.2");
        assert_eq!(err.code, codes::DOGE_TOO_NEW);
        let err = parse_err("[package]\nname = \"a\"\ndoge = \"soon\"\n");
        assert_eq!(err.code, codes::MANIFEST_INVALID);
        assert!(err.message.contains("not a version requirement"));
    }

    #[test]
    fn an_unknown_package_key_is_an_error() {
        let err = parse("doge.toml", "[package]\nname = \"a\"\nauthor = \"me\"\n").unwrap_err();
        assert!(err.message.contains("author"));
    }
    #[test]
    fn the_entry_stays_inside_the_project() {
        let entry = |value: &str| format!("[package]\nname = \"a\"\nentry = \"{value}\"\n");
        let m = parse_ok(&entry("src/app.doge"));
        assert_eq!((m.entry.as_str(), m.entry_line), ("src/app.doge", Some(3)));
        assert_eq!(parse_ok("[package]\nname = \"a\"\n").entry_line, None);
        for outside in [
            "../main.doge",
            "/etc/passwd",
            "src/../../x.doge",
            "",
            r"..\\x.doge",
        ] {
            let err = parse_err(&entry(outside));
            assert_eq!(err.code, codes::MANIFEST_INVALID, "{outside}");
            assert!(err.message.contains("not a relative path"), "{outside}");
        }
    }

    #[test]
    fn an_alias_may_not_be_a_standard_library_module() {
        let err =
            parse_err("[package]\nname = \"a\"\n[dependencies]\nnerd = { path = \"lib/nerd\" }\n");
        assert_eq!(err.code, codes::MANIFEST_INVALID);
        assert!(
            err.message.contains("is a standard library module"),
            "{}",
            err.message
        );
    }
}
