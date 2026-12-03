//! `doge --help`, `doge <command> --help`, and `doge help [command]`, rendered
//! from the [`commands`](crate::commands) table onto stdout.

use std::process::ExitCode;

use crate::args::usage_line;
use crate::commands::{Command, Flag, COMMANDS, GLOBAL_FLAGS, TOP_FLAGS};
use crate::style::{Painter, Stream};

const TAGLINE: &str = "a scripting language with Python's ease that compiles to native binaries";
const REFERENCE: &str = "https://github.com/DogeLanguage/doge/blob/main/docs/CLI.md";

pub fn print(command: Option<&Command>) -> ExitCode {
    let painter = Painter::new(Stream::Stdout);
    let text = match command {
        Some(command) => command_help(command, painter),
        None => top_help(painter),
    };
    print!("{text}");
    ExitCode::SUCCESS
}

pub fn print_version() -> ExitCode {
    println!("doge {}", env!("CARGO_PKG_VERSION"));
    ExitCode::SUCCESS
}

fn top_help(painter: Painter) -> String {
    let mut out = format!("doge {}: {TAGLINE}\n\n", env!("CARGO_PKG_VERSION"));
    out.push_str(&format!(
        "{} doge [options] <command> [args...]\n       \
         doge [options]   start the REPL, or run the script piped to stdin\n\n",
        painter.bold("Usage:")
    ));
    let rows: Vec<(String, &str)> = COMMANDS
        .iter()
        .map(|command| (command.name.to_string(), command.summary))
        .collect();
    section(&mut out, painter, "Commands:", &rows);
    let flags: Vec<&Flag> = GLOBAL_FLAGS.iter().chain(TOP_FLAGS).collect();
    section(&mut out, painter, "Options:", &flag_rows(&flags));
    out.push_str(&format!(
        "Run doge help <command> for a command's options. Every flag: {REFERENCE}\n"
    ));
    out
}

fn command_help(command: &Command, painter: Painter) -> String {
    let mut out = format!("doge {}: {}\n\n", command.name, command.summary);
    out.push_str(&format!(
        "{} {}\n\n",
        painter.bold("Usage:"),
        usage_line(command)
    ));
    let operands: Vec<(String, &str)> = command
        .operands
        .iter()
        .map(|operand| (operand.name.to_string(), operand.help))
        .collect();
    section(&mut out, painter, "Arguments:", &operands);
    let actions: Vec<(String, &str)> = command
        .actions
        .iter()
        .map(|action| (action.name.to_string(), action.help))
        .collect();
    section(&mut out, painter, "Actions:", &actions);
    let flags: Vec<&Flag> = command
        .flags
        .iter()
        .chain(GLOBAL_FLAGS)
        .filter(|flag| !flag.hidden)
        .collect();
    section(&mut out, painter, "Options:", &flag_rows(&flags));
    out
}

fn flag_rows(flags: &[&Flag]) -> Vec<(String, &'static str)> {
    flags
        .iter()
        .map(|flag| {
            let short = match flag.short {
                Some(short) => format!("-{short}, "),
                None => "    ".to_string(),
            };
            let value = match (flag.value, flag.choices) {
                (None, _) => String::new(),
                (Some(name), []) => format!(" <{name}>"),
                (Some(_), choices) => format!(" <{}>", choices.join("|")),
            };
            (format!("{short}{}{value}", flag.long), flag.help)
        })
        .collect()
}

/// A heading and two aligned columns; nothing when there are no rows.
fn section(out: &mut String, painter: Painter, heading: &str, rows: &[(String, &str)]) {
    if rows.is_empty() {
        return;
    }
    let width = rows.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    out.push_str(&painter.bold(heading));
    out.push('\n');
    for (name, help) in rows {
        out.push_str(&format!("  {name:width$}  {help}\n"));
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands;

    fn plain() -> Painter {
        Painter::new_plain()
    }

    #[test]
    fn top_help_lists_every_command_and_the_global_options() {
        let text = top_help(plain());
        for command in COMMANDS {
            let row = format!("\n  {} ", command.name);
            assert!(text.contains(&row), "{} is missing: {text}", command.name);
        }
        assert!(text.contains("-V, --version"), "{text}");
        assert!(text.contains("--color <auto|always|never>"), "{text}");
    }

    #[test]
    fn command_help_shows_usage_operands_and_visible_options_only() {
        let check = commands::command("check").expect("check is a command");
        let text = command_help(check, plain());
        assert!(
            text.contains("Usage: doge check [options] [script.doge]"),
            "{text}"
        );
        assert!(text.contains("--format <text|json>"), "{text}");
        assert!(text.contains("-h, --help"), "{text}");
        assert!(
            !text.contains("--ast"),
            "the debugging flag stays out of help: {text}"
        );
        let build = commands::command("build").expect("build is a command");
        assert!(command_help(build, plain()).contains("-o, --output <path>"));
        let cache = commands::command("cache").expect("cache is a command");
        assert!(command_help(cache, plain()).contains("Actions:\n  clean"));
    }
}
