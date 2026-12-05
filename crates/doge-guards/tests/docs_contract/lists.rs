//! Short lists the docs spell out that would otherwise drift from the code: the REPL's
//! commands, a caught error's attributes, the string escapes, and the diagnostic codes named.

use std::collections::BTreeSet;

use doge_guards::contract::{fail_unless, names, set_diff};
use doge_guards::md::{backticked, lead, table_rows};
use doge_guards::repo::doc_files;

use super::arity::compile_error;
use super::{read, required_section, CLI, ERROR_INDEX, SYNTAX};

const REPL_EDITOR: &str = "crates/dogelang/src/repl/editor.rs";
const REPL_COMMANDS: &str = "const COMMANDS";

/// Each table row's first backticked token, cut at its first space.
fn first_cell_words(rows: &[Vec<String>]) -> Vec<String> {
    rows.iter()
        .filter_map(|row| backticked(row.first()?).first().copied())
        .map(|token| token.split(' ').next().unwrap_or(token).to_string())
        .collect()
}

#[test]
fn repl_commands() {
    let source = read(REPL_EDITOR);
    let line = source
        .lines()
        .find(|line| line.starts_with(REPL_COMMANDS))
        .unwrap_or_else(|| panic!("{REPL_EDITOR} has no `{REPL_COMMANDS}`"));
    let code = names(
        line.split('"')
            .skip(1)
            .step_by(2)
            .map(|command| command.trim().to_string()),
    );
    let doc = read(CLI);
    let repl = required_section(&doc, CLI, 2, "REPL");
    let documented = names(
        first_cell_words(&table_rows(&repl.body))
            .into_iter()
            .filter(|word| word.starts_with(':')),
    );
    fail_unless(
        set_diff("CLI.md REPL command table", &documented, &code)
            .into_iter()
            .collect(),
        &format!(
            "{CLI} `## REPL` lists exactly the commands of `{REPL_COMMANDS}` in {REPL_EDITOR}."
        ),
    );
}

#[test]
fn error_attributes() {
    let doc = read(SYNTAX);
    let handling = required_section(&doc, SYNTAX, 2, "7. ");
    let documented = names(
        first_cell_words(&table_rows(&handling.body))
            .into_iter()
            .filter_map(|word| word.strip_prefix("err.").map(str::to_string)),
    );
    let code = names(doge_runtime::ERROR_ATTRIBUTES);
    fail_unless(
        set_diff("SYNTAX §7 `err.` rows", &documented, &code)
            .into_iter()
            .collect(),
        &format!(
            "{SYNTAX} §7 has one `err.<name>` row per attribute in doge-runtime \
             `ERROR_ATTRIBUTES` (error_object.rs)."
        ),
    );
}

/// The character after `\` of every escape the lexer accepts, probing each printable ASCII
/// character (`x` and `u` with valid digits after them).
fn accepted_escapes() -> BTreeSet<String> {
    (b'!'..=b'~')
        .map(char::from)
        .filter(|&c| {
            let escape = match c {
                'x' => "x41".to_string(),
                'u' => "u{41}".to_string(),
                _ => c.to_string(),
            };
            compile_error(&format!("bark \"\\{escape}\"\nwow\n")).is_none()
        })
        .map(String::from)
        .collect()
}

#[test]
fn string_escapes() {
    let doc = read(SYNTAX);
    let literals = required_section(&doc, SYNTAX, 2, "3. ");
    let documented: BTreeSet<String> = table_rows(&lead(&literals))
        .iter()
        .filter_map(|row| row.first())
        .flat_map(|cell| backticked(cell))
        .filter_map(|token| token.strip_prefix('\\')?.chars().next())
        .map(String::from)
        .collect();
    fail_unless(
        set_diff("SYNTAX §3 escape table", &documented, &accepted_escapes())
            .into_iter()
            .collect(),
        &format!(
            "{SYNTAX} §3's escape table names exactly the escapes the lexer accepts \
             (crates/doge-compiler/src/lexer/escapes.rs); docs/GRAMMAR.md's `escape` rule too."
        ),
    );
}

/// Every `E0123`/`W0123`-shaped word in `text`.
fn code_words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| {
            word.len() == 5
                && word.starts_with(['E', 'W'])
                && word[1..].bytes().all(|b| b.is_ascii_digit())
        })
        .map(str::to_string)
        .collect()
}

#[test]
fn named_codes_exist() {
    let live = names(doge_compiler::codes::ALL.iter().map(|code| code.id));
    let mut problems = Vec::new();
    for doc in doc_files().expect("list doc files") {
        if doc == ERROR_INDEX {
            continue;
        }
        for code in code_words(&read(&doc)).difference(&live) {
            problems.push(format!("{doc} names {code}, which is no diagnostic code"));
        }
    }
    fail_unless(
        problems,
        &format!(
            "Docs name only live codes from crates/doge-compiler/src/diagnostics/codes.rs; \
             {ERROR_INDEX} alone keeps the retired ones."
        ),
    );
}
