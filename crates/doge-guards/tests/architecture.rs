use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use doge_guards::ratchet::Ratchet;
use doge_guards::repo::{self, crate_dirs, read, read_rel, rel, rs_files};
use doge_guards::rust_src::{
    is_test_file, panicking_calls, plain_comment_blocks, prod_code, prod_string_literals,
    split_prod_test,
};
use doge_guards::toml_lite::{self, dependency_name, entries, is_dependency_section};

const HOME: &str = "crates/doge-guards/tests/architecture.rs";

const MAX_PROD_LINES: usize = 500;
const MAX_TEST_LINES: usize = 800;
const MAX_COMMENT_BLOCK_LINES: usize = 3;
const COMPILER_BUG_PREFIX: &str = "compiler bug:";
const CODEGEN_DIR: &str = "crates/doge-compiler/src/codegen/";
const CHECK_DIR: &str = "crates/doge-compiler/src/check/";

/// Files over the line limits, with the ceiling each may not exceed. `#tests` keys measure a
/// source file's inline `#[cfg(test)]` code.
const OVERSIZED: &[(&str, usize)] = &[];

/// Files with plain `//` blocks over `MAX_COMMENT_BLOCK_LINES`, with how many each has.
const LONG_COMMENTS: &[(&str, usize)] = &[];

/// Panicking calls outside tests whose message is not a `compiler bug:`, as `path:message`.
const PANIC_ALLOWLIST: &[&str] = &[];

const CODEGEN_USER_DIAGNOSTICS: usize = 0;

const CODEGEN_EMITTED_CONTROL_FLOW: usize = 0;

/// Crates whose production code keeps root rule 2 by clippy: each one's `lib.rs` denies every
/// `NO_PANIC_LINTS` lint outside `cfg(test)`.
const NO_PANIC_CRATES: &[&str] = &["doge-interp", "doge-runtime"];

const NO_PANIC_LINTS: &[&str] = &[
    "clippy::arithmetic_side_effects",
    "clippy::expect_used",
    "clippy::indexing_slicing",
    "clippy::panic",
    "clippy::print_stderr",
    "clippy::print_stdout",
    "clippy::string_slice",
    "clippy::todo",
    "clippy::unimplemented",
    "clippy::unreachable",
    "clippy::unwrap_used",
];

/// `#[expect]` exemptions from `NO_PANIC_LINTS`, as `path:lint`: invariants the compiler cannot
/// see, each with its reason.
const NO_PANIC_EXEMPTIONS: &[&str] = &[
    "crates/doge-interp/src/analyze.rs:clippy::expect_used",
    "crates/doge-interp/src/exec.rs:clippy::unreachable",
    "crates/doge-interp/src/exec.rs:clippy::unreachable",
    "crates/doge-interp/src/expr.rs:clippy::expect_used",
    "crates/doge-interp/src/expr.rs:clippy::unreachable",
    "crates/doge-interp/src/expr.rs:clippy::unreachable",
    "crates/doge-interp/src/natives.rs:clippy::panic",
    "crates/doge-interp/src/objects.rs:clippy::expect_used",
    "crates/doge-interp/src/scoped.rs:clippy::expect_used",
    "crates/doge-interp/src/scoped.rs:clippy::unreachable",
    "crates/doge-interp/src/session.rs:clippy::expect_used",
    "crates/doge-interp/src/session.rs:clippy::unreachable",
    "crates/doge-interp/src/tables.rs:clippy::panic",
    "crates/doge-runtime/src/codec.rs:clippy::indexing_slicing",
    "crates/doge-runtime/src/functions.rs:clippy::expect_used",
    "crates/doge-runtime/src/natives.rs:clippy::panic",
    "crates/doge-runtime/src/value/mod.rs:clippy::expect_used",
];

/// Which internal crates each crate may depend on (normal and build dependencies).
const DEPENDENCY_MATRIX: &[(&str, &[&str])] = &[
    ("doge-compiler", &[]),
    ("doge-guards", &[]),
    ("doge-interp", &["doge-compiler", "doge-runtime"]),
    ("doge-lsp", &["doge-compiler"]),
    ("doge-runtime", &[]),
    (
        "dogelang",
        &["doge-compiler", "doge-interp", "doge-lsp", "doge-runtime"],
    ),
];

struct Source {
    rel: String,
    text: String,
}

fn sources() -> Vec<Source> {
    rs_files()
        .expect("list crates/**/*.rs")
        .into_iter()
        .map(|path| Source {
            rel: rel(&path),
            text: read(&path).expect("read a Rust source"),
        })
        .collect()
}

fn verdict(result: Result<(), String>) {
    if let Err(message) = result {
        panic!("{message}");
    }
}

#[test]
fn file_sizes() {
    let mut over = BTreeMap::new();
    for source in sources() {
        if is_test_file(&source.rel) {
            let lines = source.text.lines().count();
            if lines > MAX_TEST_LINES {
                over.insert(source.rel, lines);
            }
            continue;
        }
        let (prod, test) = split_prod_test(&source.text);
        if prod.len() > MAX_PROD_LINES {
            over.insert(source.rel.clone(), prod.len());
        }
        if test.len() > MAX_TEST_LINES {
            over.insert(format!("{}#tests", source.rel), test.len());
        }
    }
    let fix = format!(
        "over the limit ({MAX_PROD_LINES} production / {MAX_TEST_LINES} test lines; \
         #[cfg(test)] code counts as test): split it by concern; see docs/ARCHITECTURE.md"
    );
    verdict(
        Ratchet {
            constant: "OVERSIZED",
            home: HOME,
            fix: &fix,
        }
        .ceilings("lines", OVERSIZED, &over),
    );
}

#[test]
fn comment_blocks() {
    let mut long = BTreeMap::new();
    for source in sources() {
        let count = plain_comment_blocks(&source.text)
            .iter()
            .filter(|block| block.len > MAX_COMMENT_BLOCK_LINES)
            .count();
        if count > 0 {
            long.insert(source.rel, count);
        }
    }
    let fix = format!(
        "a plain // comment block may be at most {MAX_COMMENT_BLOCK_LINES} lines: keep only the \
         why the next reader would get wrong; behaviour belongs in a test or docs/"
    );
    verdict(
        Ratchet {
            constant: "LONG_COMMENTS",
            home: HOME,
            fix: &fix,
        }
        .ceilings("blocks", LONG_COMMENTS, &long),
    );
}

#[test]
fn panics_are_compiler_bugs() {
    let mut offenders = Vec::new();
    for source in sources() {
        if is_test_file(&source.rel) || source.rel.ends_with("/build.rs") {
            continue;
        }
        for call in panicking_calls(&source.text) {
            let message = call.message.unwrap_or_else(|| "(no message)".to_string());
            if !message.starts_with(COMPILER_BUG_PREFIX) {
                offenders.push(format!("{}:{message}", source.rel));
            }
        }
    }
    verdict(
        Ratchet {
            constant: "PANIC_ALLOWLIST",
            home: HOME,
            fix: "a panic outside tests is a Doge compiler bug (root rules 2 and 11): start its \
                  message with `compiler bug:`, or return a catchable DogeError/Diagnostic if a \
                  user program can reach it",
        }
        .entries(PANIC_ALLOWLIST, &offenders),
    );
}

/// Every spelling of U+2014 a Rust string literal can carry.
const EM_DASHES: [&str; 3] = ["\u{2014}", "\\u{2014}", "\\u{02014}"];

#[test]
fn messages_have_no_em_dashes() {
    let mut offenders = Vec::new();
    for source in sources() {
        if !source.rel.contains("/src/") || is_test_file(&source.rel) {
            continue;
        }
        for (line, literal) in prod_string_literals(&source.text) {
            if EM_DASHES.iter().any(|dash| literal.contains(dash)) {
                offenders.push(format!("{}:{line}", source.rel));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "A string literal in production code holds an em dash (U+2014), which reads as machine \
         prose in a message. Use plain punctuation instead (a colon before a hint or example, a \
         comma, a period, or parentheses):\n  {}",
        offenders.join("\n  ")
    );
}

/// What `.gitignore` keeps out of the repo, and the vendored `skill-creator`, which follows upstream.
const EM_DASH_SKIPPED: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    ".vscode-test",
    "corpus",
    "artifacts",
    "coverage",
    "test.doge",
    ".codex/plan.md",
    ".claude/skills/skill-creator",
];

fn text_files(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if EM_DASH_SKIPPED.contains(&name.as_str())
            || EM_DASH_SKIPPED.contains(&rel(&path).as_str())
        {
            continue;
        }
        if path.is_dir() {
            text_files(&path, found);
        } else {
            found.push(path);
        }
    }
}

#[test]
fn text_has_no_em_dashes() {
    let mut files = Vec::new();
    text_files(&repo::repo_root(), &mut files);
    let mut offenders: Vec<String> = files
        .iter()
        .filter_map(|path| Some((rel(path), fs::read_to_string(path).ok()?)))
        .flat_map(|(rel, text)| {
            text.lines()
                .enumerate()
                .filter(|(_, line)| line.contains(EM_DASHES[0]))
                .map(|(at, _)| format!("{rel}:{}", at + 1))
                .collect::<Vec<_>>()
        })
        .collect();
    offenders.sort();
    assert!(
        offenders.is_empty(),
        "An em dash (U+2014) reads as machine prose; the docs, examples, skills, agent files, and \
         sources use plain punctuation instead: a colon before an explanation or list, a comma or \
         parentheses around an aside, a semicolon or a new sentence between clauses:\n  {}",
        offenders.join("\n  ")
    );
}

/// The home of the one colour rule, and the variables only it may read.
const COLOUR_RULE_HOME: &str = "crates/doge-runtime/src/color.rs";
const COLOUR_VARIABLES: [&str; 4] = ["NO_COLOR", "CLICOLOR", "CLICOLOR_FORCE", "TERM"];

#[test]
fn one_colour_rule() {
    let mut offenders = Vec::new();
    for source in sources() {
        if !source.rel.contains("/src/") || source.rel == COLOUR_RULE_HOME {
            continue;
        }
        for (line, literal) in prod_string_literals(&source.text) {
            if COLOUR_VARIABLES.contains(&literal.trim_matches('"')) {
                offenders.push(format!("{}:{line} {literal}", source.rel));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "Production code names a colour variable outside {COLOUR_RULE_HOME}. Whether a stream \
         is coloured has one rule, doge_runtime::use_color; call it (or use its NO_COLOR and \
         CLICOLOR_FORCE constants to hand a choice to a child process) instead of a second \
         copy:\n  {}",
        offenders.join("\n  ")
    );
}

fn codegen_sources() -> Vec<Source> {
    sources()
        .into_iter()
        .filter(|source| source.rel.starts_with(CODEGEN_DIR) && !is_test_file(&source.rel))
        .collect()
}

#[test]
fn codegen_user_diagnostics() {
    let count = codegen_sources()
        .iter()
        .map(|source| prod_code(&source.text).matches("with_headline(").count())
        .sum();
    verdict(
        Ratchet {
            constant: "CODEGEN_USER_DIAGNOSTICS",
            home: HOME,
            fix: "a user-facing diagnostic belongs in `check/`, so `doge check`, the LSP, and the \
                  REPL report it too; codegen may only `expect(\"compiler bug: …\")`",
        }
        .counter(
            "`with_headline(` calls in codegen",
            CODEGEN_USER_DIAGNOSTICS,
            count,
        ),
    );
}

fn emits_control_flow(literal: &str) -> bool {
    let mut rest = literal;
    loop {
        let trimmed = rest.trim_start();
        match ["\\n", "\\t", "\\"]
            .iter()
            .find_map(|escape| trimmed.strip_prefix(escape))
        {
            Some(after) => rest = after,
            None => {
                rest = trimmed;
                break;
            }
        }
    }
    ["if ", "while ", "match ", "for "]
        .iter()
        .any(|keyword| rest.starts_with(keyword))
}

#[test]
fn codegen_emitted_control_flow() {
    let count = codegen_sources()
        .iter()
        .flat_map(|source| prod_string_literals(&source.text))
        .filter(|(_, literal)| emits_control_flow(literal))
        .count();
    verdict(
        Ratchet {
            constant: "CODEGEN_EMITTED_CONTROL_FLOW",
            home: HOME,
            fix: "emitted control flow is logic: put it in a doge-runtime fn and emit one call \
                  to it (root rule 5)",
        }
        .counter(
            "string literals in codegen that emit `if`/`while`/`match`/`for`",
            CODEGEN_EMITTED_CONTROL_FLOW,
            count,
        ),
    );
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Lines where `module` is used as a path segment: `module::`, `::module`, or inside a `use`.
fn module_path_mentions(code: &str, module: &str) -> Vec<usize> {
    let bytes = code.as_bytes();
    let mut lines = Vec::new();
    for (at, _) in code.match_indices(module) {
        let end = at + module.len();
        let bounded = (at == 0 || !is_ident_byte(bytes[at - 1]))
            && (end == bytes.len() || !is_ident_byte(bytes[end]));
        if !bounded {
            continue;
        }
        let before = &code[..at];
        let as_segment =
            before.trim_end().ends_with("::") || code[end..].trim_start().starts_with("::");
        if as_segment || inside_use(before) {
            lines.push(before.matches('\n').count() + 1);
        }
    }
    lines
}

fn inside_use(before: &str) -> bool {
    let statement = before.rsplit(';').next().unwrap_or_default();
    let Some(use_at) = statement.rfind("use ") else {
        return false;
    };
    let starts_word = use_at == 0 || !is_ident_byte(statement.as_bytes()[use_at - 1]);
    starts_word
        && statement[use_at + 4..]
            .bytes()
            .all(|b| is_ident_byte(b) || b.is_ascii_whitespace() || b":{},*".contains(&b))
}

#[test]
fn check_codegen_isolated() {
    let mut offenders = Vec::new();
    for source in sources() {
        let forbidden = if source.rel.starts_with(CHECK_DIR) {
            "codegen"
        } else if source.rel.starts_with(CODEGEN_DIR) {
            "check"
        } else {
            continue;
        };
        let code = doge_guards::rust_src::scan(&source.text).code;
        for line in module_path_mentions(&code, forbidden) {
            offenders.push(format!("{}:{line} references `{forbidden}`", source.rel));
        }
    }
    assert!(
        offenders.is_empty(),
        "`check` and `codegen` depend only on `ast`/`builtins`, never each other. Move the shared \
         piece into `ast/` (or a module neither owns) and use it from both:\n  {}",
        offenders.join("\n  ")
    );
}

/// The Decimal type, the one user of `bigdecimal`, and the arithmetic that alone picks a
/// computed Decimal's scale.
const DECIMAL_TYPE: &str = "crates/doge-runtime/src/value/decimal.rs";
const DECIMAL_ARITHMETIC: &str = "crates/doge-runtime/src/ops/decimal.rs";
const DECIMAL_SCALE_CONSTRUCTOR: &str = "Decimal::from_parts";

#[test]
fn decimal_scale_has_one_home() {
    let mut offenders = Vec::new();
    for source in sources() {
        if source.rel == DECIMAL_TYPE {
            continue;
        }
        let code = doge_guards::rust_src::scan(&source.text).code;
        for line in module_path_mentions(&code, "bigdecimal") {
            offenders.push(format!("{}:{line} uses `bigdecimal`", source.rel));
        }
        if source.rel == DECIMAL_ARITHMETIC {
            continue;
        }
        for (at, _) in code.match_indices(DECIMAL_SCALE_CONSTRUCTOR) {
            let line = code[..at].matches('\n').count() + 1;
            offenders.push(format!("{}:{line} picks a Decimal's scale", source.rel));
        }
    }
    assert!(
        offenders.is_empty(),
        "A Decimal shows its scale, so one place picks it: {DECIMAL_ARITHMETIC} computes every \
         result at the scale SYNTAX.md §3 gives, over the Decimal type in {DECIMAL_TYPE}, the \
         only user of `bigdecimal` (whose own arithmetic picks scales by rules of its own). Add \
         the operation to {DECIMAL_ARITHMETIC} with its scale rule and call that instead:\n  {}",
        offenders.join("\n  ")
    );
}

struct Manifest {
    rel: String,
    text: String,
}

fn crate_manifests() -> Vec<Manifest> {
    crate_dirs()
        .expect("list crates/*")
        .into_iter()
        .map(|dir: PathBuf| {
            let path = dir.join("Cargo.toml");
            Manifest {
                rel: rel(&path),
                text: read(&path).expect("read a crate Cargo.toml"),
            }
        })
        .collect()
}

fn package_name(manifest: &Manifest) -> String {
    toml_lite::get(&manifest.text, "package", "name").expect("every crate names its package")
}

#[test]
fn crate_dependency_matrix() {
    let manifests = crate_manifests();
    let internal: BTreeSet<String> = manifests.iter().map(package_name).collect();
    let allowed: BTreeMap<&str, BTreeSet<&str>> = DEPENDENCY_MATRIX
        .iter()
        .map(|(name, deps)| (*name, deps.iter().copied().collect()))
        .collect();
    let mut problems = Vec::new();
    for manifest in &manifests {
        let name = package_name(manifest);
        let actual: BTreeSet<String> = entries(&manifest.text)
            .iter()
            .filter(|entry| {
                is_dependency_section(&entry.section)
                    && !entry.section.ends_with("dev-dependencies")
            })
            .map(|entry| dependency_name(entry).to_string())
            .filter(|dep| internal.contains(dep))
            .collect();
        let Some(expected) = allowed.get(name.as_str()) else {
            problems.push(format!(
                "{name} is not in DEPENDENCY_MATRIX: add it with the internal crates it may use, \
                 and give it a row in the AGENTS.md crate map"
            ));
            continue;
        };
        let actual: BTreeSet<&str> = actual.iter().map(String::as_str).collect();
        if &actual != expected {
            problems.push(format!(
                "{} depends on {actual:?}, the architecture allows {expected:?}: remove the \
                 edge; changing DEPENDENCY_MATRIX needs the owner's approval and a matching \
                 docs/ARCHITECTURE.md update",
                manifest.rel
            ));
        }
    }
    for name in allowed.keys() {
        if !internal.contains(*name) {
            problems.push(format!(
                "{name} is in DEPENDENCY_MATRIX but no crate has that name: remove it"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn deps_have_reasons() {
    let manifests = crate_manifests();
    let internal: BTreeSet<String> = manifests.iter().map(package_name).collect();
    let root = Manifest {
        rel: "Cargo.toml".to_string(),
        text: read_rel("Cargo.toml").expect("read the workspace Cargo.toml"),
    };
    let mut offenders = Vec::new();
    for manifest in manifests.iter().chain([&root]) {
        for entry in entries(&manifest.text) {
            let name = dependency_name(&entry);
            if is_dependency_section(&entry.section)
                && !internal.contains(name)
                && !entry.comment_above
                && !entry.trailing_comment
            {
                offenders.push(format!("{}:{} {name}", manifest.rel, entry.line));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "Every third-party dependency states why it is worth its weight (root rule 10): add a `#` \
         comment directly above the entry or trailing it:\n  {}",
        offenders.join("\n  ")
    );
}

/// Each attribute in `code` with its text, from `#[` or `#![` to the matching `]`.
fn attributes(code: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (start, _) in code.match_indices('#') {
        let rest = &code[start..];
        if !(rest.starts_with("#[") || rest.starts_with("#![")) {
            continue;
        }
        let mut depth = 0usize;
        for (at, c) in rest.char_indices() {
            match c {
                '[' => depth += 1,
                ']' if depth == 1 => {
                    found.push(&rest[..=at]);
                    break;
                }
                ']' => depth -= 1,
                _ => {}
            }
        }
    }
    found
}

/// The `clippy::` lints an attribute sets to `level`, as in `level(clippy::a, clippy::b)`.
fn lints_at(attribute: &str, level: &str) -> Vec<String> {
    let mut lints = Vec::new();
    let opener = format!("{level}(");
    for (start, _) in attribute.match_indices(&opener) {
        let before = attribute[..start].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let args = &attribute[start + opener.len()..];
        let args = &args[..args.find(')').unwrap_or(args.len())];
        lints.extend(
            args.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|token| token.starts_with("clippy::"))
                .map(str::to_string),
        );
    }
    lints
}

#[test]
fn no_panic_lints() {
    let mut problems = Vec::new();
    let mut exemptions = Vec::new();
    for krate in NO_PANIC_CRATES {
        let lib = format!("crates/{krate}/src/lib.rs");
        let code = prod_code(&read_rel(&lib).expect("read a crate's lib.rs"));
        let denied: BTreeSet<String> = attributes(&code)
            .into_iter()
            .map(|attribute| attribute.split_whitespace().collect::<String>())
            .filter(|attribute| {
                attribute.starts_with("#![deny(")
                    || attribute.starts_with("#![cfg_attr(not(test),deny(")
            })
            .flat_map(|attribute| lints_at(&attribute, "deny"))
            .collect();
        problems.extend(
            NO_PANIC_LINTS
                .iter()
                .filter(|lint| !denied.contains(**lint))
                .map(|lint| format!("{lib} does not deny {lint} outside tests")),
        );
        let dir = format!("crates/{krate}/src/");
        for source in sources() {
            if !source.rel.starts_with(&dir) || is_test_file(&source.rel) {
                continue;
            }
            let code = prod_code(&source.text);
            for attribute in attributes(&code) {
                for level in ["allow", "warn"] {
                    problems.extend(
                        lints_at(attribute, level)
                            .into_iter()
                            .filter(|lint| NO_PANIC_LINTS.contains(&lint.as_str()))
                            .map(|lint| format!("{}: {level}({lint})", source.rel)),
                    );
                }
                exemptions.extend(
                    lints_at(attribute, "expect")
                        .into_iter()
                        .filter(|lint| NO_PANIC_LINTS.contains(&lint.as_str()))
                        .map(|lint| format!("{}:{lint}", source.rel)),
                );
            }
        }
    }
    assert!(
        problems.is_empty(),
        "Root rule 2 is enforced by clippy in {NO_PANIC_CRATES:?}: keep every NO_PANIC_LINTS \
         lint denied outside tests, and never allow or warn one. Return a catchable DogeError \
         instead; a genuine invariant the compiler cannot see takes \
         #[expect(clippy::…, reason = \"…\")] and a NO_PANIC_EXEMPTIONS entry:\n  {}",
        problems.join("\n  ")
    );
    verdict(
        Ratchet {
            constant: "NO_PANIC_EXEMPTIONS",
            home: HOME,
            fix: "return a catchable DogeError, or restructure so the compiler sees the \
                  invariant (get, iterators, checked or saturating math, NonZero types)",
        }
        .entries(NO_PANIC_EXEMPTIONS, &exemptions),
    );
}
