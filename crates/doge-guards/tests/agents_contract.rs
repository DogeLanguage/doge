use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use doge_guards::contract::fail_unless;
use doge_guards::md::{backticked, is_table_row, prose_lines, section_starting, table_rows};
use doge_guards::repo::{self, crate_dirs, doc_files, read_rel, rel};

const HOME: &str = "crates/doge-guards/tests/agents_contract.rs";
const CANONICAL_SKILLS: &str = ".agents/skills";
const CLAUDE_SKILLS: &str = ".claude/skills";
/// Vendored and Claude-only: never mirrored into `.agents/skills/`.
const CLAUDE_ONLY_SKILLS: &[&str] = &["skill-creator"];
const CLAUDE_MD: &str = ".claude/CLAUDE.md";
const CLAUDE_IMPORT: &str = "@../AGENTS.md";
/// Claude Code reads no `AGENTS.md` itself; this file in a crate pulls the crate's one in.
const CRATE_CLAUDE_MD: &str = "CLAUDE.md";
const CRATE_CLAUDE_IMPORT: &str = "@AGENTS.md";
const GEMINI_SETTINGS: &str = ".gemini/settings.json";
const ROOT_AGENTS: &str = "AGENTS.md";
const MAX_PROSE_LINE_CHARS: usize = 240;
/// One Read call returns about 25,000 tokens; at roughly 2.4 bytes per token that is 60 KB.
const READ_CAP_BYTES: usize = 60_000;
const GROWTH_PERCENT: usize = 115;
const SKIPPED_DIRS: &[&str] = &[".git", "target", "node_modules"];
const SCANNED_EXTENSIONS: &[&str] = &["md", "rs", "toml", "json", "yml", "yaml", "sh", "js"];

/// Each agent-instruction file's size measured after trimming; its cap is this plus 15%, and never
/// more than `READ_CAP_BYTES`. User docs (`docs/`, `README.md`) are not capped: the spec grows with
/// the language.
const TEXT_BYTES: &[(&str, usize)] = &[
    (".agents/skills/function-index/SKILL.md", 3534),
    (".agents/skills/maintaining-agents/SKILL.md", 4767),
    (".agents/skills/writing-doge/SKILL.md", 10034),
    (".agents/skills/writing-doge/references/stdlib.md", 8411),
    (".claude/CLAUDE.md", 719),
    (".codex/PLAN.template.md", 1507),
    (".codex/README.md", 3217),
    ("AGENTS.md", 9697),
    ("crates/doge-compiler/AGENTS.md", 2739),
    ("crates/doge-guards/AGENTS.md", 2419),
    ("crates/doge-interp/AGENTS.md", 1033),
    ("crates/doge-lsp/AGENTS.md", 689),
    ("crates/doge-runtime/AGENTS.md", 3870),
    ("crates/dogelang/AGENTS.md", 2284),
];

fn read(rel: &str) -> String {
    read_rel(rel).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

/// Every file under `dir`, keyed by its `/`-separated path relative to `dir`, with `\r` stripped.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, base: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, base, found);
                continue;
            }
            let key = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let bytes: Vec<u8> = fs::read(&path)
                .unwrap_or_default()
                .into_iter()
                .filter(|&b| b != b'\r')
                .collect();
            found.insert(key, bytes);
        }
    }
    let mut found = BTreeMap::new();
    walk(dir, dir, &mut found);
    found
}

#[test]
fn skills_are_mirrored() {
    let canonical = tree(&repo::path(CANONICAL_SKILLS));
    let claude: BTreeMap<String, Vec<u8>> = tree(&repo::path(CLAUDE_SKILLS))
        .into_iter()
        .filter(|(key, _)| {
            !CLAUDE_ONLY_SKILLS
                .iter()
                .any(|skill| key.starts_with(&format!("{skill}/")))
        })
        .collect();
    let mut problems = Vec::new();
    for (key, bytes) in &canonical {
        match claude.get(key) {
            None => problems.push(format!("{CLAUDE_SKILLS}/{key} is missing")),
            Some(copy) if copy != bytes => problems.push(format!(
                "{CLAUDE_SKILLS}/{key} differs from {CANONICAL_SKILLS}"
            )),
            Some(_) => {}
        }
    }
    for key in claude.keys().filter(|key| !canonical.contains_key(*key)) {
        problems.push(format!(
            "{CLAUDE_SKILLS}/{key} has no {CANONICAL_SKILLS} original; delete it, or move it to \
             {CANONICAL_SKILLS} if it is a project skill"
        ));
    }
    fail_unless(
        problems,
        &format!(
            "{CANONICAL_SKILLS}/ is the source of every project skill and {CLAUDE_SKILLS}/ mirrors \
             it byte for byte (only {CLAUDE_ONLY_SKILLS:?} is Claude-only). Edit the canonical \
             copy, then `cp -r {CANONICAL_SKILLS}/<skill> {CLAUDE_SKILLS}/`."
        ),
    );
}

#[test]
fn tool_adapters_read_agents_md() {
    let mut problems = Vec::new();
    if !read(CLAUDE_MD)
        .lines()
        .any(|line| line.trim() == CLAUDE_IMPORT)
    {
        problems.push(format!(
            "{CLAUDE_MD} must import the shared rules with a `{CLAUDE_IMPORT}` line"
        ));
    }
    let gemini = read(GEMINI_SETTINGS);
    let file_names = gemini
        .split_once("\"fileName\"")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(list, _)| list.to_string())
        .unwrap_or_default();
    if !file_names.contains("\"AGENTS.md\"") {
        problems.push(format!(
            "{GEMINI_SETTINGS} must list \"AGENTS.md\" in context.fileName"
        ));
    }
    for dir in crate_dirs().expect("list crates/*") {
        let adapter = format!("{}/{CRATE_CLAUDE_MD}", rel(&dir));
        let text = read_rel(&adapter).unwrap_or_default();
        if text.trim() != CRATE_CLAUDE_IMPORT {
            problems.push(format!(
                "{adapter} must hold exactly one `{CRATE_CLAUDE_IMPORT}` line, so Claude Code \
                 loads the crate's rules when it opens a file there"
            ));
        }
    }
    fail_unless(
        problems,
        "AGENTS.md holds the shared rules; each tool's adapter only points at it.",
    );
}

fn scanned_files(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !SKIPPED_DIRS.contains(&name.as_str()) {
                scanned_files(&path, found);
            }
        } else if path
            .extension()
            .is_some_and(|ext| SCANNED_EXTENSIONS.iter().any(|known| ext == *known))
        {
            found.push(path);
        }
    }
}

#[test]
fn retired_skill_name_is_gone() {
    let retired = ["maintaining", "claude"].join("-");
    let mut files = Vec::new();
    scanned_files(&repo::repo_root(), &mut files);
    let mut offenders: Vec<String> = files
        .iter()
        .filter(|path| {
            fs::read_to_string(path).is_ok_and(|text| text.contains(&retired))
                || path.components().any(|c| c.as_os_str() == retired.as_str())
        })
        .map(|path| rel(path))
        .collect();
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "`{retired}` was replaced by the `maintaining-agents` skill; point these at it:\n  {}",
        offenders.join("\n  ")
    );
}

/// The agent-instruction files: every `AGENTS.md`, the Claude adapter, the canonical skills, and
/// the Codex runbooks.
fn capped_docs() -> Vec<String> {
    doc_files()
        .expect("list doc files")
        .into_iter()
        .filter(|doc| {
            doc.ends_with("AGENTS.md")
                || doc == CLAUDE_MD
                || doc.starts_with(&format!("{CANONICAL_SKILLS}/"))
                || doc.starts_with(".codex/")
        })
        .collect()
}

#[test]
fn doc_sizes() {
    let caps: BTreeMap<&str, usize> = TEXT_BYTES.iter().copied().collect();
    let mut problems = Vec::new();
    let mut measured = Vec::new();
    for doc in capped_docs() {
        let size = read(&doc).len();
        measured.push(format!("    ({doc:?}, {size}),"));
        let Some(&base) = caps.get(doc.as_str()) else {
            problems.push(format!(
                "{doc} ({size} bytes) has no TEXT_BYTES entry; add it at its trimmed size"
            ));
            continue;
        };
        let limit = (base * GROWTH_PERCENT / 100).min(READ_CAP_BYTES);
        if size > limit {
            problems.push(format!("{doc}: {size} bytes, over its cap of {limit}"));
        }
    }
    let known: BTreeSet<String> = capped_docs().into_iter().collect();
    for (doc, _) in TEXT_BYTES {
        if !known.contains(*doc) {
            problems.push(format!("{doc} is gone; remove its TEXT_BYTES entry"));
        }
    }
    fail_unless(
        problems,
        &format!(
            "Agent instructions are loaded into prompts, so they may not grow with prose. Trim first \
             (drop how-it-works text the code carries, facts another doc owns, history); raising \
             a TEXT_BYTES entry in {HOME} needs the owner's approval. Measured now:\n{}",
            measured.join("\n")
        ),
    );
}

#[test]
fn prose_lines_stay_short() {
    let mut problems = Vec::new();
    for doc in doc_files().expect("list doc files") {
        for line in prose_lines(&read(&doc)) {
            let chars = line.text.chars().count();
            if chars > MAX_PROSE_LINE_CHARS && !is_table_row(line.text) {
                problems.push(format!("{doc}:{} is {chars} characters", line.number));
            }
        }
    }
    fail_unless(
        problems,
        &format!(
            "Wrap prose at {MAX_PROSE_LINE_CHARS} characters without changing words, never inside \
             backticks; table rows and code blocks are exempt."
        ),
    );
}

#[test]
fn crates_have_agents_and_map_rows() {
    let root = read(ROOT_AGENTS);
    let map = section_starting(&root, 2, "Crate map")
        .unwrap_or_else(|| panic!("{ROOT_AGENTS} has no `## Crate map` section; {HOME} reads it"));
    let rows: BTreeSet<String> = table_rows(&map.body)
        .iter()
        .flat_map(|row| {
            backticked(&row[0])
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut problems = Vec::new();
    for dir in crate_dirs().expect("list crates/*") {
        let crate_rel = rel(&dir);
        if !dir.join("AGENTS.md").is_file() {
            problems.push(format!(
                "{crate_rel} has no AGENTS.md; add one with `## Layout` and crate rules"
            ));
        }
        if !rows.contains(&format!("{crate_rel}/")) {
            problems.push(format!("{ROOT_AGENTS} crate map has no `{crate_rel}/` row"));
        }
    }
    fail_unless(
        problems,
        "Every crate has its own AGENTS.md and one row in the root crate map; run the \
         maintaining-agents skill after adding or removing a crate.",
    );
}
