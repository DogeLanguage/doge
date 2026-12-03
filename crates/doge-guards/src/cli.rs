//! The `doge` command table, read from the binary's own source so the docs
//! guards compare the docs with the list the argument parser uses, and the
//! commands a doc names.

#[path = "../../dogelang/src/commands.rs"]
mod commands;

use std::collections::{BTreeMap, BTreeSet};

use crate::md::{backticked, table_rows, Line};

pub use commands::{command, Command, Flag, COMMANDS, GLOBAL_FLAGS, TOP_FLAGS};

/// Every command name.
pub fn command_names() -> BTreeSet<String> {
    COMMANDS
        .iter()
        .map(|command| command.name.to_string())
        .collect()
}

/// The command a backticked `doge <command> …` names.
pub fn subcommand_of(token: &str) -> Option<String> {
    let word = token.strip_prefix("doge ")?.split_whitespace().next()?;
    word.chars()
        .all(|c| c.is_ascii_lowercase())
        .then(|| word.to_string())
}

/// Each command a table's first column names, with the first row naming it.
pub fn table_commands(lines: &[Line<'_>]) -> BTreeMap<String, String> {
    let mut rows = BTreeMap::new();
    for row in table_rows(lines) {
        let first = row.first().map_or("", String::as_str);
        for name in backticked(first).into_iter().filter_map(subcommand_of) {
            rows.entry(name).or_insert_with(|| row.join(" | "));
        }
    }
    rows
}

/// Options the CLI doc leaves out: a command's option belongs in its row of the
/// commands table (`rows`), a hidden or global option anywhere backticked in `doc`.
pub fn undocumented_flags(doc: &str, rows: &BTreeMap<String, String>) -> Vec<String> {
    let mut missing = Vec::new();
    for command in COMMANDS {
        let row = rows.get(command.name).map_or("", String::as_str);
        for flag in command.flags {
            let text = if flag.hidden { doc } else { row };
            if !text.contains(flag.long) {
                missing.push(format!("doge {} {}", command.name, flag.long));
            }
        }
    }
    for flag in GLOBAL_FLAGS.iter().chain(TOP_FLAGS) {
        if !doc.contains(&format!("`{}", flag.long)) {
            missing.push(format!("doge {}", flag.long));
        }
    }
    missing
}
