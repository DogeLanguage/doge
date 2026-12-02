use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use doge_guards::ratchet::Ratchet;
use doge_guards::repo::{crate_dirs, read, read_rel, rel, rs_files};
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
const OVERSIZED: &[(&str, usize)] = &[
    ("crates/doge-compiler/src/ast/mod.rs", 543),
    ("crates/doge-compiler/src/codegen/calls.rs", 625),
    ("crates/doge-compiler/src/codegen/stmt.rs", 541),
    ("crates/doge-compiler/src/codegen/tests.rs", 1074),
    ("crates/doge-compiler/src/parser/expr.rs", 580),
    ("crates/doge-compiler/src/parser/stmt.rs", 726),
    ("crates/doge-compiler/src/stdlib.rs", 729),
    ("crates/doge-runtime/src/stdlib/dson.rs", 543),
    ("crates/doge-runtime/src/stdlib/howl.rs", 574),
    ("crates/dogelang/tests/cli.rs", 993),
];

/// Files with plain `//` blocks over `MAX_COMMENT_BLOCK_LINES`, with how many each has.
const LONG_COMMENTS: &[(&str, usize)] = &[
    ("crates/doge-compiler/src/codegen/calls.rs", 2),
    ("crates/doge-compiler/src/codegen/stmt.rs", 1),
    ("crates/doge-compiler/tests/check_examples.rs", 1),
    ("crates/doge-interp/src/call.rs", 1),
    ("crates/doge-interp/src/natives.rs", 1),
    ("crates/dogelang/src/build.rs", 1),
];

/// Panicking calls outside tests whose message is not a `compiler bug:`, as `path:message`.
const PANIC_ALLOWLIST: &[&str] = &[
    "crates/doge-compiler/src/codegen/expr.rs:(no message)",
    "crates/doge-compiler/src/parser/stmt.rs:parse_path_import entered only on a string token",
    "crates/doge-interp/src/analyze.rs:interp bug: function definition was not analyzed",
    "crates/doge-interp/src/call.rs:a method frame always binds self",
    "crates/doge-interp/src/call.rs:checker guarantees a parent defines the method",
    "crates/doge-interp/src/call.rs:checker guarantees super is inside a method",
    "crates/doge-interp/src/call.rs:checker guarantees the class has a parent",
    "crates/doge-interp/src/call.rs:guarded to an Ident base",
    "crates/doge-interp/src/call.rs:guarded: base is an import",
    "crates/doge-interp/src/call.rs:interp bug: a method id points at a native",
    "crates/doge-interp/src/call.rs:interp bug: a method id points at a native",
    "crates/doge-interp/src/exec.rs:unpack_value returns the collector last",
    "crates/doge-interp/src/exec.rs:unpack_value returns the collector last",
    "crates/doge-interp/src/pack.rs:checked length",
    "crates/doge-interp/src/pack.rs:checked length",
    "crates/doge-runtime/src/methods/bytes.rs:checked arity",
    "crates/doge-runtime/src/methods/bytes.rs:checked arity",
    "crates/doge-runtime/src/methods/bytes.rs:checked arity",
    "crates/doge-runtime/src/ops/compare.rs:in_ always yields a Bool",
    "crates/dogelang/src/main.rs:spawning the interpreter thread",
    "crates/dogelang/src/main.rs:the interpreter thread panicked",
];

const CODEGEN_USER_DIAGNOSTICS: usize = 22;

const CODEGEN_EMITTED_CONTROL_FLOW: usize = 14;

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
                "{name} is not in DEPENDENCY_MATRIX — add it with the internal crates it may use, \
                 and give it a row in the AGENTS.md crate map"
            ));
            continue;
        };
        let actual: BTreeSet<&str> = actual.iter().map(String::as_str).collect();
        if &actual != expected {
            problems.push(format!(
                "{} depends on {actual:?}, the architecture allows {expected:?} — remove the \
                 edge; changing DEPENDENCY_MATRIX needs the owner's approval and a matching \
                 docs/ARCHITECTURE.md update",
                manifest.rel
            ));
        }
    }
    for name in allowed.keys() {
        if !internal.contains(*name) {
            problems.push(format!(
                "{name} is in DEPENDENCY_MATRIX but no crate has that name — remove it"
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
