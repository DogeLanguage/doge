use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use doge_guards::contract::{fail_unless, names};
use doge_guards::md::{
    anchors, backticked, backticked_tokens, body_text, links, prose_lines, section_starting,
    table_rows,
};
use doge_guards::ratchet::Ratchet;
use doge_guards::repo::{
    self, crate_dirs, doc_files, files_with_extension, read_rel, rel, rs_files,
};
use doge_guards::rust_src;
use doge_guards::toml_lite;

const HOME: &str = "crates/doge-guards/tests/docs_hygiene.rs";
const STDLIB: &str = "docs/STDLIB.md";
const DOCS_INDEX: &str = "docs/README.md";
const README: &str = "README.md";
/// The root of a repository file on GitHub: such a link is checked like a relative one.
const REPO_BLOB: &str = "https://github.com/DogeLanguage/doge/blob/main/";
const ERRORS_MD: &str = "docs/ERRORS.md";
const CLI: &str = "docs/CLI.md";
const SKILL: &str = ".agents/skills/writing-doge/SKILL.md";
const SKILL_STDLIB: &str = ".agents/skills/writing-doge/references/stdlib.md";
const SYNTAX: &str = "docs/SYNTAX.md";
const RESERVED_SECTION: &str = "1.3 ";
const FUSED_KEYWORD: &str = "oh no";
const LIST_THRESHOLD: usize = 6;
const REPO_PATH_PREFIXES: &[&str] = &[
    "crates/",
    "docs/",
    "examples/",
    "scripts/",
    "editors/",
    ".github/",
    ".agents/",
    ".claude/",
    ".codex/",
    ".gemini/",
];
/// Gitignored per-task files: present while someone works, never in a checkout.
const LOCAL_ONLY_PATHS: &[&str] = &[".codex/plan.md"];
const PLACEHOLDER_CHARS: &[char] = &['<', '>', '*', '{', '}', '…'];
/// A folder bullet naming `<dir>/<module>.rs` covers one file per stdlib module.
const MODULE_PLACEHOLDER: &str = "<module>";
const ENTRY_FILES: &[&str] = &["lib.rs", "main.rs", "tests.rs", "mod.rs"];
const HISTORY_PHRASES: &[&str] = &[
    "previously",
    "formerly",
    "no longer",
    "as before",
    "kept as-is",
    "for now",
    "not yet",
    "used to be",
    "will be added",
];

/// Docs with history or roadmap phrases, with how many each may still hold.
const HISTORY_WORDS: &[(&str, usize)] = &[];

fn read(rel: &str) -> String {
    read_rel(rel).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

fn without_rs(token: &str) -> &str {
    let token = token.strip_prefix("src/").unwrap_or(token);
    token.strip_suffix(".rs").unwrap_or(token)
}

/// The `## Layout` bullets of a crate's AGENTS.md, continuation lines joined.
fn layout_bullets(agents: &str) -> Vec<String> {
    let Some(layout) = section_starting(agents, 2, "Layout") else {
        return Vec::new();
    };
    let mut bullets: Vec<String> = Vec::new();
    for line in layout.body {
        if let Some(item) = line.text.strip_prefix("- ") {
            bullets.push(item.to_string());
        } else if line.text.starts_with(' ') {
            if let Some(last) = bullets.last_mut() {
                last.push(' ');
                last.push_str(line.text.trim());
            }
        }
    }
    bullets
}

fn dir_entries(dir: &Path) -> Vec<(String, bool)> {
    let mut found: Vec<(String, bool)> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read {}: {error}", rel(dir)))
        .filter_map(Result::ok)
        .map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, path.is_dir())
        })
        .filter(|(name, is_dir)| {
            if *is_dir {
                name != "tests"
            } else {
                name.ends_with(".rs") && !ENTRY_FILES.contains(&name.as_str())
            }
        })
        .collect();
    found.sort();
    found
}

#[test]
fn crate_layout() {
    let modules = names(doge_compiler::MODULES.iter().map(|m| m.name));
    let mut problems = Vec::new();
    for dir in crate_dirs().expect("list crates/*") {
        let agents_rel = format!("{}/AGENTS.md", rel(&dir));
        let bullets = layout_bullets(&read(&agents_rel));
        let tokens: Vec<BTreeSet<String>> = bullets
            .iter()
            .map(|bullet| names(backticked(bullet).into_iter().map(without_rs)))
            .collect();
        let src = dir.join("src");
        for (name, is_dir) in dir_entries(&src) {
            let key = if is_dir {
                format!("{name}/")
            } else {
                without_rs(&name).to_string()
            };
            let Some(bullet) = tokens.iter().find(|set| set.contains(&key)) else {
                problems.push(format!("{agents_rel}: `## Layout` never names `{key}`"));
                continue;
            };
            if !is_dir {
                continue;
            }
            let per_module = bullet.contains(&format!("{key}{MODULE_PLACEHOLDER}"));
            for (file, _) in dir_entries(&src.join(&name))
                .into_iter()
                .filter(|(_, nested)| !nested)
            {
                let stem = without_rs(&file).to_string();
                let named = bullet.contains(&stem) || bullet.contains(&format!("{key}{stem}"));
                let by_placeholder = per_module && modules.contains(&stem);
                if !named && !by_placeholder {
                    problems.push(format!(
                        "{agents_rel}: the `{key}` bullet never names `{stem}`"
                    ));
                }
            }
        }
        for token in tokens.iter().flatten() {
            let path_like = token.contains('/') || token.ends_with(".rs");
            if !path_like || token.contains(PLACEHOLDER_CHARS) {
                continue;
            }
            let bases = [dir.clone(), src.clone(), repo::repo_root()];
            let exists = bases.iter().any(|base| {
                let candidate = base.join(token.trim_end_matches('/'));
                candidate.exists() || candidate.with_extension("rs").exists()
            });
            if !exists {
                problems.push(format!(
                    "{agents_rel}: `## Layout` names `{token}`, which does not exist"
                ));
            }
        }
    }
    fail_unless(
        problems,
        "Each crate's AGENTS.md `## Layout` names every file and folder in its `src/` (a folder's \
         bullet names each file in it, or `<dir>/<module>.rs` for one file per stdlib module) and \
         nothing that is gone. Update the \
         bullet in the same change that adds, moves, or removes the file.",
    );
}

fn is_repo_path(token: &str) -> bool {
    REPO_PATH_PREFIXES
        .iter()
        .any(|prefix| token.starts_with(prefix))
        && !token.contains(PLACEHOLDER_CHARS)
}

fn strip_line_suffix(token: &str) -> &str {
    match token.rsplit_once(':') {
        Some((path, lines)) if lines.chars().all(|c| c.is_ascii_digit() || c == '-') => path,
        _ => token,
    }
}

/// Resolves `target` against the directory of the repo-relative `doc`, folding `..`.
fn resolve(doc: &str, target: &str) -> String {
    let mut parts: Vec<&str> = doc.split('/').collect();
    parts.pop();
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(segment),
        }
    }
    parts.join("/")
}

#[test]
fn paths_exist() {
    let mut problems = Vec::new();
    let mut local_only_named = BTreeSet::new();
    for doc in doc_files().expect("list doc files") {
        let text = read(&doc);
        for line in prose_lines(&text) {
            for token in backticked(line.text) {
                let path = strip_line_suffix(token.split_whitespace().next().unwrap_or(""));
                if LOCAL_ONLY_PATHS.contains(&path) {
                    local_only_named.insert(path.to_string());
                } else if is_repo_path(path) && !repo::path(path.trim_end_matches('/')).exists() {
                    problems.push(format!("{doc}:{} `{token}` does not exist", line.number));
                }
            }
        }
        for (line, target) in links(&text) {
            let in_repo = target.strip_prefix(REPO_BLOB);
            if in_repo.is_none() && (target.contains("://") || target.starts_with("mailto:")) {
                continue;
            }
            let path = in_repo.unwrap_or(&target);
            let (file, anchor) = path.split_once('#').unwrap_or((path, ""));
            let file = if file.is_empty() {
                doc.clone()
            } else if in_repo.is_some() {
                file.to_string()
            } else {
                resolve(&doc, file)
            };
            if !repo::path(&file).exists() {
                problems.push(format!("{doc}:{line} link `{target}` points at nothing"));
            } else if !anchor.is_empty()
                && file.ends_with(".md")
                && !anchors(&read(&file)).contains(anchor)
            {
                problems.push(format!(
                    "{doc}:{line} link `{target}` names no heading in {file}"
                ));
            }
        }
    }
    for stale in LOCAL_ONLY_PATHS
        .iter()
        .filter(|p| !local_only_named.contains(**p))
    {
        problems.push(format!(
            "`{stale}` is no longer named in any doc; remove it from LOCAL_ONLY_PATHS in {HOME}"
        ));
    }
    fail_unless(
        problems,
        "A backticked repo path, a link, and a link's `#anchor` must exist: fix the path, or \
         write a placeholder (`<name>`) when it is a pattern rather than a file.",
    );
}

fn backticked_words(line: &str) -> BTreeSet<String> {
    backticked(line)
        .into_iter()
        .flat_map(|span| span.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')))
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

#[test]
fn lists_live_in_owner_docs() {
    let modules = names(doge_compiler::MODULES.iter().map(|m| m.name));
    let builtins = names(doge_compiler::BUILTINS.iter().map(|b| b.name));
    let error_kinds = names(doge_compiler::BUILTIN_CLASSES.iter().copied());
    let stdlib_owners = [STDLIB, SKILL_STDLIB];
    let lists = [
        (
            "stdlib modules",
            &modules,
            &stdlib_owners[..],
            "docs/STDLIB.md#modules",
        ),
        (
            "builtins",
            &builtins,
            &stdlib_owners[..],
            "docs/STDLIB.md#builtins-no-import-needed",
        ),
        (
            "subcommands",
            &doge_guards::cli::command_names(),
            &[CLI][..],
            "docs/CLI.md#commands",
        ),
        (
            "error kinds",
            &error_kinds,
            &[STDLIB, SKILL][..],
            "docs/STDLIB.md#error-classes",
        ),
    ];
    let mut problems = Vec::new();
    for doc in doc_files().expect("list doc files") {
        for line in prose_lines(&read(&doc)) {
            let words = backticked_words(line.text);
            for (what, list, owners, owner_link) in &lists {
                let named = words.intersection(list).count();
                if named >= LIST_THRESHOLD && !owners.contains(&doc.as_str()) {
                    problems.push(format!(
                        "{doc}:{} names {named} {what}; link to {owner_link} instead",
                        line.number
                    ));
                }
            }
        }
    }
    fail_unless(
        problems,
        "Every list has one owner doc (docs/ARCHITECTURE.md §0); elsewhere, link to it. Naming \
         a few as examples is fine.",
    );
}

#[test]
fn history_words() {
    let mut measured = BTreeMap::new();
    for doc in doc_files().expect("list doc files") {
        let text = read(&doc).to_lowercase();
        let hits: usize = HISTORY_PHRASES
            .iter()
            .map(|phrase| text.matches(phrase).count())
            .sum();
        if hits > 0 {
            measured.insert(doc, hits);
        }
    }
    let fix = format!(
        "docs describe the current state only: drop history and roadmap phrasing ({}); an open \
         plan is a GitHub issue",
        HISTORY_PHRASES.join(", ")
    );
    if let Err(message) = (Ratchet {
        constant: "HISTORY_WORDS",
        home: HOME,
        fix: &fix,
    })
    .ceilings("phrases", HISTORY_WORDS, &measured)
    {
        panic!("{message}");
    }
}

#[test]
fn history_words_in_rust_comments() {
    let mut problems = Vec::new();
    for file in rs_files().expect("list Rust files") {
        let text = repo::read(&file).expect("read a Rust file");
        for (line, comment) in comment_texts(&text) {
            let lower = comment.to_lowercase();
            if let Some(phrase) = HISTORY_PHRASES.iter().find(|p| lower.contains(*p)) {
                problems.push(format!("{}:{line}: \"{phrase}\"", rel(&file)));
            }
        }
    }
    fail_unless(
        problems,
        &format!(
            "Comments describe the code as it is: drop history and roadmap phrasing ({}); an \
             open plan is a GitHub issue",
            HISTORY_PHRASES.join(", ")
        ),
    );
}

/// Each `//` comment's text with its line number, read from where the code on its line ends.
fn comment_texts(text: &str) -> Vec<(usize, String)> {
    let scan = rust_src::scan(text);
    let code: Vec<&str> = scan.code.lines().collect();
    let lines: Vec<&str> = text.lines().collect();
    scan.line_comments
        .iter()
        .filter_map(|comment| {
            let index = comment.line.checked_sub(1)?;
            let start = code.get(index)?.trim_end().len();
            Some((comment.line, lines.get(index)?.get(start..)?.to_string()))
        })
        .collect()
}

fn imports(file: &Path) -> Vec<std::path::PathBuf> {
    let dir = file.parent().unwrap_or(Path::new(""));
    repo::read(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.strip_prefix("so "))
        .filter(|rest| !rest.contains('='))
        .map(|rest| {
            let target = rest.split(" aka ").next().unwrap_or(rest).trim();
            match target.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
                Some(path) => dir.join(path),
                None => dir.join(format!("{target}.doge")),
            }
        })
        .filter(|path| path.is_file())
        .collect()
}

#[test]
fn examples_have_out_or_are_imported() {
    let examples = repo::path("examples");
    let all = files_with_extension(&examples, "doge").expect("list examples/**/*.doge");
    let in_project = |file: &Path| {
        file.ancestors()
            .take_while(|dir| *dir != examples)
            .any(|dir| dir.join("doge.toml").is_file())
    };
    let mut problems = Vec::new();
    for project in fs::read_dir(&examples).expect("read examples/").flatten() {
        let dir = project.path();
        if dir.join("doge.toml").is_file() && !dir.join("expected.out").is_file() {
            problems.push(format!("{} has no expected.out", rel(&dir)));
        }
    }
    let loose: Vec<&std::path::PathBuf> = all.iter().filter(|file| !in_project(file)).collect();
    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut frontier: Vec<std::path::PathBuf> = loose
        .iter()
        .filter(|file| file.with_extension("out").is_file())
        .map(|file| file.to_path_buf())
        .collect();
    while let Some(file) = frontier.pop() {
        if reached.insert(rel(&file)) {
            frontier.extend(imports(&file));
        }
    }
    for file in loose {
        if !reached.contains(&rel(file)) {
            problems.push(format!(
                "{} has no .out and no example with one imports it",
                rel(file)
            ));
        }
    }
    fail_unless(
        problems,
        "Every example runs as a test (root rule 6): give it a sibling `.out` with its expected \
         stdout, or import it (`so name`) from an example that has one. A project example needs \
         an `expected.out`.",
    );
}

/// The words of `.doge` source outside comments and string text; an interpolation hole is code.
fn code_words(source: &str) -> BTreeSet<String> {
    fn code(chars: &[char], mut at: usize, in_hole: bool, out: &mut String) -> usize {
        let mut depth = 0usize;
        while let Some(&c) = chars.get(at) {
            match c {
                '#' => {
                    while chars.get(at).is_some_and(|&c| c != '\n') {
                        at += 1;
                    }
                    continue;
                }
                '"' => {
                    let raw = at > 0
                        && chars[at - 1] == 'r'
                        && !(at > 1 && (chars[at - 2].is_alphanumeric() || chars[at - 2] == '_'));
                    at = string(chars, at, raw, out);
                    out.push(' ');
                    continue;
                }
                '{' if in_hole => depth += 1,
                '}' if in_hole && depth == 0 => return at + 1,
                '}' if in_hole => depth -= 1,
                _ => {}
            }
            out.push(c);
            at += 1;
        }
        at
    }
    fn string(chars: &[char], at: usize, raw: bool, out: &mut String) -> usize {
        let triple = chars.get(at..at + 3) == Some(&['"'; 3][..]);
        let mut at = at + if triple { 3 } else { 1 };
        while let Some(&c) = chars.get(at) {
            match c {
                '"' if !triple => return at + 1,
                '"' if chars.get(at..at + 3) == Some(&['"'; 3][..]) => return at + 3,
                '\\' if !raw => at += 2,
                '{' if !raw => {
                    out.push(' ');
                    at = code(chars, at + 1, true, out);
                }
                _ => at += 1,
            }
        }
        at
    }
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::new();
    code(&chars, 0, false, &mut out);
    let words: Vec<&str> = out
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .collect();
    let fused = words.windows(2).any(|pair| pair == ["oh", "no"]);
    words
        .into_iter()
        .map(str::to_string)
        .chain(fused.then(|| FUSED_KEYWORD.to_string()))
        .collect()
}

#[test]
fn code_words_skip_comments_and_string_text_but_not_holes() {
    let words = code_words(
        "bark \"for {len(xs)} if\" # while\nbark r\"{in}\" \"\"\"\nand\n\"\"\"\noh  no err!",
    );
    assert_eq!(
        words,
        names(["bark", "len", "xs", "r", "oh", "no", "err", FUSED_KEYWORD])
    );
}

#[test]
fn examples_cover_the_language() {
    let syntax = read(SYNTAX);
    let reserved: BTreeSet<String> = section_starting(&syntax, 3, RESERVED_SECTION)
        .map(|section| {
            backticked_tokens(&body_text(&section))
                .into_iter()
                .map(|(_, token)| token.to_string())
                .collect()
        })
        .unwrap_or_else(|| {
            panic!("{SYNTAX} has no `### {RESERVED_SECTION}…` section; {HOME} reads it")
        });
    let used: BTreeSet<String> = files_with_extension(&repo::path("examples"), "doge")
        .expect("list examples/**/*.doge")
        .iter()
        .flat_map(|file| code_words(&repo::read(file).unwrap_or_default()))
        .collect();
    let keywords = doge_compiler::keyword_names()
        .chain([FUSED_KEYWORD])
        .filter(|word| !reserved.contains(*word));
    let builtins = doge_compiler::BUILTINS.iter().map(|builtin| builtin.name);
    let modules = doge_compiler::MODULES
        .iter()
        .filter(|module| {
            module.funcs.is_empty() || module.funcs.iter().any(|f| f.successor.is_none())
        })
        .map(|module| module.name);
    let problems: Vec<String> = keywords
        .map(|word| ("keyword", word))
        .chain(builtins.map(|word| ("builtin", word)))
        .chain(modules.map(|word| ("module", word)))
        .filter(|(_, word)| !used.contains(*word))
        .map(|(kind, word)| format!("the {kind} `{word}` appears in no example"))
        .collect();
    fail_unless(
        problems,
        "Every keyword (but the reserved words, SYNTAX §1.3), builtin, and stdlib module (but a \
         deprecated one, whose warning a parity case covers) is used by an `examples/*.doge` that \
         runs on both engines (root rule 6). Add one, with its `.out`.",
    );
}

#[test]
fn docs_index() {
    let doc_rows = |rel: &str| -> Vec<String> {
        let doc = read(rel);
        table_rows(&prose_lines(&doc))
            .into_iter()
            .filter(|row| row[0].contains(".md]("))
            .map(|row| row.join(" | "))
            .collect()
    };
    let readme: Vec<String> = doc_rows(README)
        .iter()
        .map(|row| row.replace(&format!("]({REPO_BLOB}docs/"), "]("))
        .collect();
    assert_eq!(
        readme,
        doc_rows(DOCS_INDEX),
        "{DOCS_INDEX} owns the docs index; the {README} `## Documentation` table repeats its rows \
         word for word, links prefixed with `{REPO_BLOB}docs/`. Edit {DOCS_INDEX}, then copy its rows."
    );
}

#[test]
fn issue_urls_match_the_repository() {
    let manifest = read("Cargo.toml");
    let expected = format!(
        "{}/issues",
        toml_lite::get(&manifest, "workspace.package", "repository")
            .expect("[workspace.package] sets repository")
    );
    let mut texts: Vec<(String, String)> = repo::rs_files()
        .expect("list crates/**/*.rs")
        .iter()
        .map(|path| (repo::rel(path), repo::read(path).unwrap_or_default()))
        .collect();
    texts.push((ERRORS_MD.to_string(), read(ERRORS_MD)));
    let mut problems = Vec::new();
    for (file, text) in &texts {
        for (at, _) in text.match_indices("https://github.com/") {
            let url: String = text[at..]
                .chars()
                .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | ')' | '\\' | '`'))
                .collect();
            if url.ends_with("/issues") && url != expected {
                problems.push(format!("{file}: {url}"));
            }
        }
    }
    fail_unless(
        problems,
        &format!(
            "The bug-report URL is the workspace `repository` plus `/issues` ({expected}); every \
             copy in the code and {ERRORS_MD} must match it."
        ),
    );
}
