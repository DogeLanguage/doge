use std::collections::{BTreeMap, BTreeSet};

use doge_guards::cli::{command_names, subcommand_of, table_commands, undocumented_flags};
use doge_guards::contract::{fail_unless, names, set_diff};
use doge_guards::md::{
    backticked, backticked_tokens, body_text, call_name, lead, section_starting, sections,
    table_rows, Section,
};
use doge_guards::repo::{self, crate_dirs, doc_files, read_rel};
use doge_guards::rust_src::enum_variants;
use doge_guards::toml_lite::{self, dependency_name, entries, is_dependency_section};

#[path = "docs_contract/grammar.rs"]
mod grammar;

const HOME: &str = "crates/doge-guards/tests/docs_contract.rs";
const STDLIB: &str = "docs/STDLIB.md";
const SYNTAX: &str = "docs/SYNTAX.md";
const CLI: &str = "docs/CLI.md";
const ARCHITECTURE: &str = "docs/ARCHITECTURE.md";
const README: &str = "README.md";
const SKILL: &str = ".agents/skills/writing-doge/SKILL.md";
const SKILL_STDLIB: &str = ".agents/skills/writing-doge/references/stdlib.md";
const COMMANDS_RS: &str = "crates/dogelang/src/commands.rs";
const VALUE_RS: &str = "crates/doge-runtime/src/value/mod.rs";
const ERROR_RS: &str = "crates/doge-runtime/src/error.rs";
const ERROR_INDEX: &str = "crates/doge-compiler/ERROR_INDEX.md";
const CODES_RS: &str = "crates/doge-compiler/src/diagnostics/codes.rs";
const TM_GRAMMAR: &str = "editors/vscode/syntaxes/doge.tmLanguage.json";
const TOKENIZER: &str = "editors/vscode/src/tokenizer.js";
const FUSED_KEYWORD: &str = "oh no";

fn read(rel: &str) -> String {
    read_rel(rel).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

fn required_section<'a>(doc: &'a str, rel: &str, level: usize, prefix: &str) -> Section<'a> {
    section_starting(doc, level, prefix).unwrap_or_else(|| {
        panic!(
            "{rel} has no `{} {prefix}…` heading; restore it, the docs guards in {HOME} read it",
            "#".repeat(level)
        )
    })
}

fn first_cell_calls(section: &Section<'_>) -> BTreeSet<String> {
    table_rows(&section.body)
        .iter()
        .flat_map(|row| {
            backticked(row.first().map_or("", String::as_str))
                .into_iter()
                .map(|token| call_name(token).to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

fn mentioned_calls(section: &Section<'_>) -> BTreeSet<String> {
    backticked_tokens(&body_text(section))
        .into_iter()
        .map(|(_, token)| call_name(token).to_string())
        .collect()
}

fn module_members(module: &doge_compiler::Module) -> BTreeSet<String> {
    module
        .funcs
        .iter()
        .map(|f| f.name.to_string())
        .chain(module.consts.iter().map(|(name, _)| name.to_string()))
        .collect()
}

fn module_names() -> Vec<String> {
    doge_compiler::MODULES
        .iter()
        .map(|m| m.name.to_string())
        .collect()
}

fn builtin_names() -> BTreeSet<String> {
    names(doge_compiler::BUILTINS.iter().map(|b| b.name))
}

fn keyword_set() -> BTreeSet<String> {
    names(doge_compiler::keyword_names().chain([FUSED_KEYWORD]))
}

#[test]
fn stdlib_modules() {
    let doc = read(STDLIB);
    let table = required_section(&doc, STDLIB, 2, "Modules");
    let rows = table_rows(&lead(&table));
    let listed: Vec<String> = rows
        .iter()
        .map(|row| {
            backticked(&row[0])
                .first()
                .copied()
                .unwrap_or("")
                .to_string()
        })
        .collect();
    let mut problems = Vec::new();
    if listed != module_names() {
        problems.push(format!(
            "the `## Modules` table lists {listed:?}; doge_compiler::MODULES has {:?}",
            module_names()
        ));
    }
    for module in doge_compiler::MODULES {
        let code = module_members(module);
        if let Some(row) = rows
            .iter()
            .find(|row| row[0] == format!("`{}`", module.name))
        {
            let doc_members = names(
                backticked(row.get(1).map_or("", String::as_str))
                    .into_iter()
                    .map(call_name),
            );
            problems.extend(set_diff(
                &format!("`{}` row members", module.name),
                &doc_members,
                &code,
            ));
        }
        match section_starting(&doc, 3, &format!("`{}`", module.name)) {
            None => problems.push(format!("no level-3 section headed `{}`", module.name)),
            Some(section) => {
                let mentioned = mentioned_calls(&section);
                let missing: Vec<&String> = code.difference(&mentioned).collect();
                if !missing.is_empty() {
                    problems.push(format!(
                        "the `{}` section never mentions {missing:?}",
                        module.name
                    ));
                }
            }
        }
    }
    fail_unless(
        problems,
        &format!(
            "{STDLIB} owns the stdlib list: one `## Modules` row per module in \
             crates/doge-compiler/src/stdlib.rs `MODULES` order with every member, and a \
             level-3 section headed by the backticked module name that mentions each member."
        ),
    );
}

#[test]
fn builtins() {
    let doc = read(STDLIB);
    let section = required_section(&doc, STDLIB, 2, "Builtins");
    fail_unless(
        set_diff(
            "`## Builtins` table",
            &first_cell_calls(&section),
            &builtin_names(),
        )
        .into_iter()
        .collect(),
        &format!(
            "{STDLIB} `## Builtins` lists exactly the builtins in \
             crates/doge-compiler/src/builtins.rs `BUILTINS`, one row each."
        ),
    );
}

fn method_sections(doc: &str) -> BTreeMap<String, Section<'_>> {
    sections(doc)
        .into_iter()
        .filter(|s| s.level == 3)
        .filter_map(|s| Some((s.title.strip_suffix(" methods")?.to_string(), s)))
        .collect()
}

#[test]
fn methods() {
    let doc = read(STDLIB);
    let found = method_sections(&doc);
    let tables: BTreeMap<String, BTreeSet<String>> = doge_runtime::METHOD_TABLES
        .iter()
        .map(|(type_name, methods)| (type_name.to_string(), names(methods.iter().map(|m| m.name))))
        .collect();
    let mut problems = Vec::new();
    for (type_name, methods) in &tables {
        match found.get(type_name) {
            None => problems.push(format!("no `### {type_name} methods` section")),
            Some(section) => problems.extend(set_diff(
                &format!("`### {type_name} methods` table"),
                &first_cell_calls(section),
                methods,
            )),
        }
    }
    for type_name in found.keys().filter(|t| !tables.contains_key(*t)) {
        problems.push(format!(
            "`### {type_name} methods` names a type without built-in methods"
        ));
    }
    fail_unless(
        problems,
        &format!(
            "{STDLIB} has one `### <Type> methods` section per doge_runtime::METHOD_TABLES entry \
             (crates/doge-runtime/src/methods/mod.rs), its table listing exactly those methods."
        ),
    );
}

fn syntax_keywords() -> BTreeSet<String> {
    let doc = read(SYNTAX);
    let mut found = BTreeSet::new();
    let doge = required_section(&doc, SYNTAX, 3, "1.1 ");
    for row in table_rows(&doge.body) {
        found.extend(backticked(&row[0]).into_iter().map(str::to_string));
    }
    for prefix in ["1.2 ", "1.3 "] {
        let section = required_section(&doc, SYNTAX, 3, prefix);
        found.extend(
            backticked_tokens(&body_text(&section))
                .into_iter()
                .map(|(_, token)| token)
                .filter(|token| token.chars().all(|c| c.is_ascii_lowercase()))
                .map(str::to_string),
        );
    }
    found
}

#[test]
fn keywords() {
    fail_unless(
        set_diff("SYNTAX §1.1–1.3", &syntax_keywords(), &keyword_set())
            .into_iter()
            .collect(),
        &format!(
            "{SYNTAX} §1 owns the keyword list: §1.1's table, §1.2 and §1.3 together name \
             exactly crates/doge-compiler/src/keywords.rs `KEYWORDS` plus the fused `oh no`."
        ),
    );
}

/// Alternation words of every `(a|b|c)` group in a grammar regex.
fn alternation_words(pattern: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut rest = pattern;
    while let Some(open) = rest.find('(') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let group = &after[..close];
        if group
            .chars()
            .all(|c| c.is_ascii_alphabetic() || c == '_' || c == '|')
        {
            words.extend(group.split('|').map(str::to_string));
        }
        rest = &after[close + 1..];
    }
    if pattern.contains("oh\\\\s+no") {
        words.push(FUSED_KEYWORD.to_string());
    }
    words
}

/// `(regex, scope name)` for each `"match"` in the grammar, paired with the next `"name"`.
fn grammar_patterns(grammar: &str) -> Vec<(String, String)> {
    let quoted_after = |line: &str, key: &str| -> Option<String> {
        let rest = line.split_once(&format!("\"{key}\":"))?.1.trim();
        let rest = rest.strip_prefix('"')?;
        let mut end = 0;
        let bytes = rest.as_bytes();
        while end < bytes.len() && !(bytes[end] == b'"' && (end == 0 || bytes[end - 1] != b'\\')) {
            end += 1;
        }
        Some(rest[..end].to_string())
    };
    let lines: Vec<&str> = grammar.lines().collect();
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let Some(pattern) = quoted_after(line, "match") else {
            continue;
        };
        let scope = lines[at..]
            .iter()
            .find_map(|next| quoted_after(next, "name"))
            .unwrap_or_default();
        found.push((pattern, scope));
    }
    found
}

fn js_set(source: &str, constant: &str) -> BTreeSet<String> {
    let Some(start) = source.find(&format!("const {constant} = new Set([")) else {
        panic!("{TOKENIZER} has no `const {constant} = new Set([…])`; {HOME} reads it");
    };
    let body = &source[start..];
    let body = &body[..body.find("]);").unwrap_or(body.len())];
    body.split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

#[test]
fn editor_keywords_match() {
    let grammar = read(TM_GRAMMAR);
    let mut keyword_words = BTreeSet::new();
    let mut module_words = BTreeSet::new();
    let mut builtin_words = BTreeSet::new();
    let mut class_words = BTreeSet::new();
    for (pattern, scope) in grammar_patterns(&grammar) {
        let words = alternation_words(&pattern);
        let keyword_scopes = ["keyword.other", "keyword.control", "constant.language"];
        if keyword_scopes
            .iter()
            .any(|prefix| scope.starts_with(prefix))
        {
            keyword_words.extend(words);
        } else if scope.starts_with("support.class.module") {
            module_words.extend(words);
        } else if scope.starts_with("support.function.builtin") {
            builtin_words.extend(words);
        } else if scope.starts_with("support.class.builtin") {
            class_words.extend(words);
        }
    }
    let mut problems = Vec::new();
    problems.extend(set_diff(
        &format!("{TM_GRAMMAR} keyword patterns"),
        &keyword_words,
        &keyword_set(),
    ));
    problems.extend(set_diff(
        &format!("{TM_GRAMMAR} module pattern"),
        &module_words,
        &names(module_names()),
    ));
    problems.extend(set_diff(
        &format!("{TM_GRAMMAR} builtin pattern"),
        &builtin_words,
        &builtin_names(),
    ));
    problems.extend(set_diff(
        &format!("{TM_GRAMMAR} built-in class pattern"),
        &class_words,
        &names(doge_compiler::BUILTIN_CLASSES),
    ));
    let tokenizer = read(TOKENIZER);
    let reserved = js_set(&tokenizer, "RESERVED");
    let split_fused = names(doge_compiler::keyword_names().chain(["oh", "no"]));
    problems.extend(set_diff(
        &format!("{TOKENIZER} RESERVED"),
        &reserved,
        &split_fused,
    ));
    for constant in ["KEYWORD_ALONE", "KEYWORD_WITH_NAME"] {
        let extra: Vec<String> = js_set(&tokenizer, constant)
            .difference(&reserved)
            .cloned()
            .collect();
        if !extra.is_empty() {
            problems.push(format!(
                "{TOKENIZER} {constant} holds non-keywords {extra:?}"
            ));
        }
    }
    fail_unless(
        problems,
        "The VS Code grammar and tokenizer highlight exactly the language's keywords, modules, \
         builtins, and built-in classes: update the editor file to match crates/doge-compiler \
         (keywords.rs, stdlib.rs, builtins.rs, symbols.rs), never the other way round.",
    );
}

/// The commands a table under `## <title>` names, with their rows.
fn command_rows(rel: &str, title: &str) -> BTreeMap<String, String> {
    let doc = read(rel);
    table_commands(&required_section(&doc, rel, 2, title).body)
}

#[test]
fn cli_commands() {
    let commands = command_names();
    let skill = read(SKILL);
    let running = required_section(&skill, SKILL, 2, "Running");
    let skill_commands: BTreeSet<String> = running
        .body
        .iter()
        .filter(|line| line.text.starts_with("- "))
        .flat_map(|line| backticked(line.text).into_iter().filter_map(subcommand_of))
        .collect();
    let rows = command_rows(CLI, "Commands");
    let mut problems = Vec::new();
    for (what, listed) in [
        (
            format!("{CLI} `## Commands`"),
            rows.keys().cloned().collect(),
        ),
        (
            format!("{README} `## Usage`"),
            command_rows(README, "Usage").into_keys().collect(),
        ),
        (format!("{SKILL} `## Running…` list"), skill_commands),
    ] {
        problems.extend(set_diff(&what, &listed, &commands));
    }
    fail_unless(
        problems,
        &format!(
            "`COMMANDS` in {COMMANDS_RS} is the list of subcommands: {CLI} (the owner), the \
             README usage table, and the writing-doge CLI list each name all of them."
        ),
    );
}

#[test]
fn cli_flags() {
    fail_unless(
        undocumented_flags(&read(CLI), &command_rows(CLI, "Commands")),
        &format!(
            "{CLI} documents every option in {COMMANDS_RS}: a command's option in its \
             `## Commands` row (a hidden one anywhere in the file), and the global options \
             backticked anywhere."
        ),
    );
}

#[test]
fn skill_stdlib_mirror() {
    let doc = read(SKILL_STDLIB);
    let mut problems = Vec::new();
    let builtins = required_section(&doc, SKILL_STDLIB, 2, "Builtins");
    problems.extend(set_diff(
        "Builtins table",
        &first_cell_calls(&builtins),
        &builtin_names(),
    ));
    for (type_name, methods) in doge_runtime::METHOD_TABLES {
        let code = names(methods.iter().map(|m| m.name));
        let Some(section) = section_starting(&doc, 2, &format!("{type_name} methods")) else {
            problems.push(format!("no `## {type_name} methods` section"));
            continue;
        };
        let listed = if table_rows(&section.body).is_empty() {
            mentioned_calls(&section)
                .intersection(&code)
                .cloned()
                .collect()
        } else {
            first_cell_calls(&section)
        };
        problems.extend(set_diff(&format!("{type_name} methods"), &listed, &code));
    }
    let modules = required_section(&doc, SKILL_STDLIB, 2, "Modules");
    let module_set = names(module_names());
    let mut covered = BTreeSet::new();
    for section in sections(&body_text(&modules))
        .iter()
        .filter(|s| s.level == 3)
    {
        let named: Vec<String> = backticked(section.title)
            .into_iter()
            .map(str::to_string)
            .filter(|name| module_set.contains(name))
            .collect();
        if named.is_empty() {
            problems.push(format!("`### {}` names no stdlib module", section.title));
        }
        let mentioned = mentioned_calls(section);
        for module in doge_compiler::MODULES
            .iter()
            .filter(|m| named.contains(&m.name.to_string()))
        {
            let missing: Vec<String> = module_members(module)
                .difference(&mentioned)
                .cloned()
                .collect();
            if !missing.is_empty() {
                problems.push(format!("`{}` never mentions {missing:?}", module.name));
            }
        }
        covered.extend(named);
    }
    problems.extend(set_diff("module headings", &covered, &module_set));
    fail_unless(
        problems,
        &format!(
            "{SKILL_STDLIB} is the one permitted copy of the stdlib lists (skills stay \
             self-contained): keep its builtins, methods, and per-module sections equal to the \
             code, then mirror it to .claude/skills/."
        ),
    );
}

/// The user-facing type names `Value::type_name` returns, scanned from value/mod.rs.
fn value_type_names() -> BTreeSet<String> {
    let source = read(VALUE_RS);
    let body = source
        .split_once("pub fn type_name(&self)")
        .map(|(_, rest)| rest.split_once("\n    }\n").map_or(rest, |(body, _)| body))
        .unwrap_or_default();
    body.lines()
        .filter_map(|line| line.split_once("=> \"")?.1.split('"').next())
        .map(str::to_string)
        .collect()
}

#[test]
fn value_variants() {
    let variants = names(enum_variants(&read(VALUE_RS), "Value"));
    let syntax = read(SYNTAX);
    let types = required_section(&syntax, SYNTAX, 2, "3. ");
    let documented: BTreeSet<String> = table_rows(&types.body)
        .iter()
        .map(|row| row[0].clone())
        .take_while(|cell| cell.chars().all(|c| c.is_ascii_alphabetic()))
        .collect();
    let mut problems: Vec<String> =
        set_diff("SYNTAX §3 type table", &documented, &value_type_names())
            .into_iter()
            .collect();
    for doc in doc_files().expect("list doc files") {
        for (line, token) in backticked_tokens(&read(&doc)) {
            for mention in token.split("Value::").skip(1) {
                let variant: String = mention
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                let is_constructor = variant.starts_with(|c: char| c.is_ascii_lowercase());
                if !is_constructor && !variants.contains(&variant) {
                    problems.push(format!("{doc}:{line} names `Value::{variant}`"));
                }
            }
        }
    }
    fail_unless(
        problems,
        &format!(
            "The Value variants live in {VALUE_RS}: the {SYNTAX} §3 type table lists every \
             `type_name`, and a doc naming `Value::X` names a real variant (link to value/mod.rs \
             rather than copying the enum)."
        ),
    );
}

#[test]
fn error_kinds() {
    let kinds = names(enum_variants(&read(ERROR_RS), "ErrorKind"));
    let syntax = read(SYNTAX);
    let handling = required_section(&syntax, SYNTAX, 2, "7. ");
    let row = table_rows(&handling.body)
        .into_iter()
        .find(|row| row[0] == "`err.type`")
        .unwrap_or_default();
    let in_syntax = names(backticked(row.get(2).map_or("", String::as_str)));
    let skill = read(SKILL);
    let bullet: Vec<&str> = skill
        .lines()
        .skip_while(|line| !line.contains("**Errors are structured.**"))
        .enumerate()
        .take_while(|(at, line)| *at == 0 || line.starts_with("  "))
        .map(|(_, line)| line)
        .collect();
    let in_skill = names(
        bullet
            .iter()
            .flat_map(|line| backticked(line))
            .filter(|token| token.starts_with(|c: char| c.is_ascii_uppercase())),
    );
    let mut problems = Vec::new();
    problems.extend(set_diff("SYNTAX §7 `err.type` row", &in_syntax, &kinds));
    problems.extend(set_diff(
        "writing-doge `Errors are structured` line",
        &in_skill,
        &kinds,
    ));
    fail_unless(
        problems,
        &format!(
            "The error categories are `ErrorKind` in {ERROR_RS}: {SYNTAX} §7 and the \
             writing-doge skill name exactly those."
        ),
    );
}

#[test]
fn error_index() {
    let entries: BTreeSet<String> = read(ERROR_INDEX)
        .lines()
        .filter_map(|line| line.strip_prefix("### "))
        .map(|title| title.split(':').next().unwrap_or(title).to_string())
        .collect();
    let kinds = names(enum_variants(&read(ERROR_RS), "ErrorKind"));
    let ids = doge_compiler::codes::ALL.iter().map(|code| code.id);
    let codes = names(ids.chain(doge_compiler::codes::RETIRED.iter().copied()));
    let indexed_codes = entries.difference(&kinds).cloned().collect();
    let problems = [
        set_diff("error index codes", &indexed_codes, &codes),
        set_diff(
            "error index kinds",
            &entries.intersection(&kinds).cloned().collect(),
            &kinds,
        ),
    ];
    fail_unless(
        problems.into_iter().flatten().collect(),
        &format!(
            "{ERROR_INDEX} has one `### <key>` entry per code in {CODES_RS} and per `ErrorKind` \
             in {ERROR_RS}, and no other: add the missing entries (cause, example, fix), drop stale ones."
        ),
    );
}

#[test]
fn deps_table() {
    let doc = read(ARCHITECTURE);
    let section = required_section(&doc, ARCHITECTURE, 3, "Dependencies");
    let column =
        |row: &[String], at: usize| names(backticked(row.get(at).map_or("", String::as_str)));
    let documented: BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> =
        table_rows(&section.body)
            .iter()
            .filter_map(|row| {
                let name = backticked(&row[0]).first()?.to_string();
                Some((name, (column(row, 1), column(row, 2))))
            })
            .collect();
    let manifests: Vec<String> = crate_dirs()
        .expect("list crates/*")
        .iter()
        .map(|dir| repo::read(&dir.join("Cargo.toml")).expect("read a crate Cargo.toml"))
        .collect();
    let internal = names(
        manifests
            .iter()
            .filter_map(|text| toml_lite::get(text, "package", "name")),
    );
    let mut problems = Vec::new();
    for text in &manifests {
        let name = toml_lite::get(text, "package", "name").expect("every crate names its package");
        let deps = names(
            entries(text)
                .iter()
                .filter(|e| {
                    is_dependency_section(&e.section) && !e.section.ends_with("dev-dependencies")
                })
                .map(|e| dependency_name(e).to_string()),
        );
        let (own, third): (BTreeSet<String>, BTreeSet<String>) =
            deps.into_iter().partition(|dep| internal.contains(dep));
        match documented.get(&name) {
            None => problems.push(format!("no row for `{name}`")),
            Some((listed_own, listed_third)) => {
                problems.extend(set_diff(&format!("`{name}` internal"), listed_own, &own));
                problems.extend(set_diff(
                    &format!("`{name}` third-party"),
                    listed_third,
                    &third,
                ));
            }
        }
    }
    for name in documented.keys().filter(|n| !internal.contains(*n)) {
        problems.push(format!("row for unknown crate `{name}`"));
    }
    fail_unless(
        problems,
        &format!(
            "{ARCHITECTURE} `### Dependencies` owns the dependency list: one row per crate naming \
             exactly its `[dependencies]`/`[build-dependencies]` (dev-dependencies excluded), \
             internal and third-party in their own columns (`none` when empty)."
        ),
    );
}

/// The arity wording the owner chose: `2 arguments`, `1 or 2 arguments`, `1 to 3 arguments`.
fn owner_arity(min: usize, max: usize) -> String {
    match max - min {
        0 if min == 1 => "1 argument".to_string(),
        0 => format!("{min} arguments"),
        1 => format!("{min} or {max} arguments"),
        _ => format!("{min} to {max} arguments"),
    }
}

fn compile_error(source: &str) -> Option<String> {
    let diags = doge_compiler::load("parity.doge", source).map_or_else(
        |diags| diags,
        |program| doge_compiler::check_program(&program),
    );
    let error =
        |diag: &&doge_compiler::Diagnostic| diag.severity() == doge_compiler::Severity::Error;
    diags.iter().find(error).map(|diag| diag.message.clone())
}

fn args(count: usize) -> String {
    vec!["1"; count].join(", ")
}

#[test]
fn arity_wording_parity() {
    let mut problems = Vec::new();
    for (min, max) in [
        (0usize, 0usize),
        (1, 1),
        (2, 2),
        (0, 1),
        (1, 2),
        (1, 3),
        (0, 2),
    ] {
        let mut params: Vec<String> = (0..min).map(|i| format!("p{i}")).collect();
        params.extend((min..max).map(|i| format!("p{i} = 0")));
        let header = if params.is_empty() {
            "such f:".to_string()
        } else {
            format!("such f much {}:", params.join(", "))
        };
        for got in [min.checked_sub(1), Some(max + 1)].into_iter().flatten() {
            let expected = format!("f takes {}, got {got}", owner_arity(min, max));
            let source = format!("{header}\n    return 0\nwow\nf({})\nwow\n", args(got));
            let compiled = compile_error(&source).unwrap_or_default();
            let runtime = doge_runtime::function_arity_error("f", min, Some(max), got).message;
            for (engine, said) in [("compiler", compiled), ("runtime", runtime)] {
                if said != expected {
                    problems.push(format!("{engine}: {said:?}, expected {expected:?}"));
                }
            }
        }
    }
    for min in 0..=3usize {
        for max in [None, Some(min), Some(min + 1), Some(min + 2)] {
            for got in 0..=5 {
                let compiler = format!(
                    "f takes {}, got {got}",
                    doge_compiler::arity_phrase(min, max)
                );
                let runtime = doge_runtime::function_arity_error("f", min, max, got).message;
                if compiler != runtime {
                    problems.push(format!("compiler {compiler:?} != runtime {runtime:?}"));
                }
            }
        }
    }
    for min in 1..=2usize {
        let required: Vec<String> = (0..min).map(|i| format!("p{i}")).collect();
        let source = format!(
            "such f much {}, many rest:\n    return 0\nwow\nf({})\nwow\n",
            required.join(", "),
            args(min - 1)
        );
        let noun = if min == 1 { "argument" } else { "arguments" };
        let expected = format!("f takes at least {min} {noun}, got {}", min - 1);
        let said = compile_error(&source).unwrap_or_default();
        if said != expected {
            problems.push(format!("compiler: {said:?}, expected {expected:?}"));
        }
    }
    let bounded = doge_compiler::BUILTINS
        .iter()
        .filter(|builtin| builtin.shape != doge_compiler::BuiltinShape::Variadic);
    for builtin in bounded {
        let (min, max) = builtin.arity_range();
        let source = format!("{}({})\nwow\n", builtin.name, args(max + 1));
        let expected = format!(
            "{} takes {}, got {}",
            builtin.name,
            owner_arity(min, max),
            max + 1
        );
        let said = compile_error(&source).unwrap_or_default();
        if said != expected {
            problems.push(format!("compiler: {said:?}, expected {expected:?}"));
        }
    }
    for module in doge_compiler::MODULES {
        for func in module.funcs {
            let (min, max) = func.arity_range();
            let call = format!("{}.{}", module.name, func.name);
            let source = format!("so {}\n{call}({})\nwow\n", module.name, args(max + 1));
            let expected = format!("{call} takes {}, got {}", owner_arity(min, max), max + 1);
            let said = compile_error(&source).unwrap_or_default();
            if said != expected {
                problems.push(format!("compiler: {said:?}, expected {expected:?}"));
            }
        }
    }
    fail_unless(
        problems,
        "Arity errors read the same in the checker and the runtime: `takes 2 arguments` when \
         exact, `takes 1 or 2 arguments` when one is optional, `takes 1 to 3 arguments` for a \
         wider range, `takes at least 1 argument` for a variadic. Word them through \
         `doge_compiler::arity_phrase` and the runtime's `arity_phrase`, kept equal.",
    );
}
