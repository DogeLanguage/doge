//! Reads `doge`'s arguments against the [`commands`](crate::commands) table:
//! `--long value`, `--long=value`, `-s value`, `-svalue`, `--` to end options,
//! options anywhere among a command's operands except after a forwarding
//! command's script, and a usage error (exit 2) with a did-you-mean otherwise.

use std::ffi::{OsStr, OsString};
use std::process::ExitCode;

use crate::commands::{
    self, Arity, Command, Flag, COLOR, COMMANDS, GLOBAL_FLAGS, HELP, TOP_FLAGS, VERSION,
};
use crate::EXIT_USAGE;

const USAGE_HEADLINE: &str = "very usage. much confuse.";
const OPTIONS_END: &str = "--";
const SCRIPT_EXT: &str = ".doge";

pub enum Invocation {
    Run(Parsed),
    /// `--help`, `-h`, or `doge help`: for one command, or for `doge` itself.
    Help(Option<&'static Command>),
    Version,
    /// `doge` with no command.
    Bare,
}

pub struct Parsed {
    pub command: &'static Command,
    values: Vec<(&'static str, Option<OsString>)>,
    pub operands: Vec<OsString>,
    /// A forwarding command's arguments for the script.
    pub forwarded: Vec<OsString>,
}

impl Parsed {
    pub fn has(&self, flag: &Flag) -> bool {
        self.values.iter().any(|(long, _)| *long == flag.long)
    }

    pub fn value(&self, flag: &Flag) -> Option<&OsStr> {
        self.values
            .iter()
            .find(|(long, _)| *long == flag.long)
            .and_then(|(_, value)| value.as_deref())
    }

    /// The value as text, or a usage error when it is not UTF-8.
    pub fn text(&self, flag: &Flag) -> Result<Option<String>, UsageError> {
        self.value(flag)
            .map(|value| {
                value.to_str().map(str::to_string).ok_or_else(|| {
                    UsageError::new(
                        Some(self.command),
                        format!(
                            "the value of {} is not valid text: {}",
                            flag.long,
                            value.to_string_lossy()
                        ),
                    )
                })
            })
            .transpose()
    }

    pub fn operand(&self, index: usize) -> Option<&OsStr> {
        self.operands.get(index).map(OsString::as_os_str)
    }

    pub fn usage_error(&self, problem: impl Into<String>) -> UsageError {
        UsageError::new(Some(self.command), problem.into())
    }
}

/// What was wrong with the arguments, for the command they were meant for.
pub struct UsageError {
    command: Option<&'static Command>,
    problem: String,
    fix: Option<String>,
}

impl UsageError {
    fn new(command: Option<&'static Command>, problem: String) -> UsageError {
        UsageError {
            command,
            problem,
            fix: None,
        }
    }

    fn fix(mut self, fix: Option<String>) -> UsageError {
        self.fix = fix;
        self
    }

    pub fn render(&self) -> String {
        let (usage, help) = match self.command {
            Some(command) => (usage_line(command), format!("doge {} --help", command.name)),
            None => (
                "doge [options] <command> [args...]".to_string(),
                "doge --help".to_string(),
            ),
        };
        let fix = match &self.fix {
            Some(fix) => format!("{fix} (see {help})"),
            None => format!("run {help} to see what it takes"),
        };
        format!(
            "{USAGE_HEADLINE}\n\n  {}\n  usage: {usage}\n\nsuch fix: {fix}",
            self.problem
        )
    }

    /// Prints the error to stderr; the exit code is 2.
    pub fn report(&self) -> ExitCode {
        crate::style::eprint_report(&self.render());
        ExitCode::from(EXIT_USAGE)
    }
}

/// `doge check [options] [script.doge]`.
pub fn usage_line(command: &Command) -> String {
    let mut line = format!("doge {} [options]", command.name);
    for operand in command.operands {
        let shown = match operand.arity {
            Arity::Required => format!(" <{}>", operand.name),
            Arity::Optional => format!(" [{}]", operand.name),
            Arity::Many | Arity::Forwarded => format!(" [{}...]", operand.name),
        };
        line.push_str(&shown);
    }
    line
}

pub fn parse(args: &[OsString]) -> Result<Invocation, UsageError> {
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == OPTIONS_END {
            return match rest.next() {
                Some(name) => command_invocation(name, rest.as_slice()),
                None => Ok(Invocation::Bare),
            };
        }
        let Some(text) = option_text(arg) else {
            return command_invocation(arg, rest.as_slice());
        };
        let (flag, value) = read_option(text, &mut rest, &[GLOBAL_FLAGS, TOP_FLAGS], None)?;
        match flag.long {
            long if long == HELP.long => return Ok(Invocation::Help(None)),
            long if long == VERSION.long => return Ok(Invocation::Version),
            _ => apply_global(flag, value.as_deref()),
        }
    }
    Ok(Invocation::Bare)
}

fn command_invocation(name: &OsStr, args: &[OsString]) -> Result<Invocation, UsageError> {
    parse_command(lookup_command(name)?, args)
}

/// The command named `name`, or a usage error that suggests the closest one.
pub fn lookup_command(name: &OsStr) -> Result<&'static Command, UsageError> {
    let text = name.to_string_lossy();
    if let Some(command) = commands::command(&text) {
        return Ok(command);
    }
    let fix = if text.ends_with(SCRIPT_EXT) || std::path::Path::new(name).is_file() {
        Some(format!("run a script with doge bark {text}"))
    } else {
        closest(&text, COMMANDS.iter().map(|command| command.name))
            .map(|name| format!("did you mean doge {name}?"))
    };
    Err(UsageError::new(None, format!("doge has no command {text}")).fix(fix))
}

fn parse_command(command: &'static Command, args: &[OsString]) -> Result<Invocation, UsageError> {
    let mut parsed = Parsed {
        command,
        values: Vec::new(),
        operands: Vec::new(),
        forwarded: Vec::new(),
    };
    let positional: Vec<Arity> = command
        .operands
        .iter()
        .map(|operand| operand.arity)
        .collect();
    let mut options_done = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if !options_done && arg == OPTIONS_END {
            options_done = true;
            continue;
        }
        if let Some(text) = option_text(arg).filter(|_| !options_done) {
            let (flag, value) = read_option(
                text,
                &mut rest,
                &[command.flags, GLOBAL_FLAGS],
                Some(command),
            )?;
            if flag.long == HELP.long {
                return Ok(Invocation::Help(Some(command)));
            }
            if flag.long == COLOR.long {
                apply_global(flag, value.as_deref());
            } else if parsed.has(flag) {
                return Err(parsed.usage_error(format!("{} is given twice", shown_flag(flag))));
            } else {
                parsed.values.push((flag.long, value));
            }
            continue;
        }
        parsed.operands.push(arg.clone());
        if positional.get(parsed.operands.len()) == Some(&Arity::Forwarded) {
            let mut forwarded = rest.as_slice();
            if forwarded.first().is_some_and(|first| first == OPTIONS_END) {
                forwarded = &forwarded[1..];
            }
            parsed.forwarded = forwarded.to_vec();
            break;
        }
    }
    check_operands(&parsed)?;
    Ok(Invocation::Run(parsed))
}

fn check_operands(parsed: &Parsed) -> Result<(), UsageError> {
    let command = parsed.command;
    let required = command
        .operands
        .iter()
        .filter(|operand| operand.arity == Arity::Required);
    if let Some(missing) = required.clone().nth(parsed.operands.len()) {
        return Err(parsed.usage_error(format!(
            "doge {} needs <{}>: {}",
            command.name, missing.name, missing.help
        )));
    }
    let unbounded = command
        .operands
        .iter()
        .any(|operand| operand.arity == Arity::Many);
    let slots = command
        .operands
        .iter()
        .filter(|operand| operand.arity != Arity::Forwarded)
        .count();
    if !unbounded && parsed.operands.len() > slots {
        let extra = parsed.operands[slots].to_string_lossy();
        let problem = match command.operands.first() {
            Some(operand) => format!(
                "doge {} takes one {}, got another: {extra}",
                command.name, operand.name
            ),
            None => format!("doge {} takes no arguments, got {extra}", command.name),
        };
        return Err(parsed.usage_error(problem));
    }
    if let (false, Some(action)) = (command.actions.is_empty(), parsed.operand(0)) {
        let action = action.to_string_lossy();
        if !command.actions.iter().any(|known| known.name == action) {
            let names: Vec<&str> = command.actions.iter().map(|known| known.name).collect();
            let fix = closest(&action, names.iter().copied())
                .map(|name| format!("did you mean doge {} {name}?", command.name));
            return Err(parsed
                .usage_error(format!(
                    "doge {} takes {}, not {action}",
                    command.name,
                    one_of(&names)
                ))
                .fix(fix));
        }
    }
    Ok(())
}

/// `arg` as option text when it is one: starts with `-` and is more than `-`
/// (a lone `-` names stdin).
fn option_text(arg: &OsStr) -> Option<String> {
    let text = arg.to_string_lossy();
    (text.starts_with('-') && text.len() > 1 && arg != OPTIONS_END).then(|| text.into_owned())
}

fn read_option(
    text: String,
    rest: &mut std::slice::Iter<'_, OsString>,
    allowed: &[&'static [Flag]],
    command: Option<&'static Command>,
) -> Result<(&'static Flag, Option<OsString>), UsageError> {
    let flags = || allowed.iter().flat_map(|group| group.iter());
    let (flag, inline) = match text.strip_prefix("--") {
        Some(long) => {
            let (name, inline) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (long, None),
            };
            let found = flags().find(|flag| &flag.long[2..] == name);
            (found, inline)
        }
        None => {
            let mut chars = text[1..].chars();
            let short = chars.next();
            let attached: String = chars.collect();
            let found = flags().find(|flag| flag.short.is_some() && flag.short == short);
            let attached = (!attached.is_empty()).then_some(attached);
            match found {
                Some(flag) if flag.value.is_none() && attached.is_some() => (None, None),
                found => (found, attached),
            }
        }
    };
    let who = command.map_or("doge".to_string(), |command| {
        format!("doge {}", command.name)
    });
    let Some(flag) = flag else {
        let name = text.split('=').next().unwrap_or(&text);
        let fix = closest(
            name.trim_start_matches('-'),
            flags()
                .filter(|flag| !flag.hidden)
                .map(|flag| &flag.long[2..]),
        )
        .map(|long| format!("did you mean --{long}?"));
        return Err(UsageError::new(command, format!("{who} has no option {name}")).fix(fix));
    };
    let Some(value_name) = flag.value else {
        if inline.is_some() {
            return Err(UsageError::new(
                command,
                format!("{} takes no value", flag.long),
            ));
        }
        return Ok((flag, None));
    };
    let value = match inline {
        Some(value) => OsString::from(value),
        None => rest.next().cloned().ok_or_else(|| {
            UsageError::new(
                command,
                format!(
                    "{} needs a value: {} <{value_name}>",
                    shown_flag(flag),
                    flag.long
                ),
            )
        })?,
    };
    if !flag.choices.is_empty() {
        let given = value.to_string_lossy();
        if !flag.choices.contains(&given.as_ref()) {
            let fix = closest(&given, flag.choices.iter().copied())
                .map(|choice| format!("did you mean {} {choice}?", flag.long));
            return Err(UsageError::new(
                command,
                format!("{} takes {}, not {given}", flag.long, one_of(flag.choices)),
            )
            .fix(fix));
        }
    }
    Ok((flag, Some(value)))
}

fn apply_global(flag: &Flag, value: Option<&OsStr>) {
    if flag.long == COLOR.long {
        if let Some(choice) = value.and_then(OsStr::to_str) {
            crate::style::set_color(choice);
        }
    }
}

/// `a`, `a or b`, `a, b or c`.
fn one_of(words: &[&str]) -> String {
    match words.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// `-o/--output`, or `--format`.
fn shown_flag(flag: &Flag) -> String {
    match flag.short {
        Some(short) => format!("-{short}/{}", flag.long),
        None => flag.long.to_string(),
    }
}

/// The candidate closest to `given`, when it is close enough to be a typo.
fn closest<'a>(given: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    candidates
        .map(|candidate| (distance(given, candidate), candidate))
        .filter(|(distance, candidate)| *distance <= (candidate.chars().count() / 3).max(1))
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate)
}

/// Edit distance counting a swap of two neighbours as one edit (optimal string
/// alignment), so `tset` is one edit from `test`.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let width = b.len() + 1;
    let mut table: Vec<usize> = vec![0; (a.len() + 1) * width];
    for (i, row) in table.chunks_mut(width).enumerate() {
        row[0] = i;
    }
    for (j, cell) in table.iter_mut().take(width).enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (table[(i - 1) * width + j] + 1)
                .min(table[i * width + j - 1] + 1)
                .min(table[(i - 1) * width + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(table[(i - 2) * width + j - 2] + 1);
            }
            table[i * width + j] = best;
        }
    }
    table[a.len() * width + b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn run(list: &[&str]) -> Parsed {
        match parse(&args(list)) {
            Ok(Invocation::Run(parsed)) => parsed,
            Ok(_) => panic!("expected a command for {list:?}"),
            Err(err) => panic!("{list:?}: {}", err.render()),
        }
    }

    fn problem(list: &[&str]) -> String {
        match parse(&args(list)) {
            Err(err) => err.render(),
            Ok(_) => panic!("expected a usage error for {list:?}"),
        }
    }

    #[test]
    fn values_follow_a_space_or_an_equals_sign() {
        let parsed = run(&[
            "build",
            "-o",
            "out",
            "--target=x86_64-unknown-linux-gnu",
            "a.doge",
        ]);
        assert_eq!(parsed.value(&commands::OUTPUT), Some(OsStr::new("out")));
        assert_eq!(
            parsed.value(&commands::TARGET),
            Some(OsStr::new("x86_64-unknown-linux-gnu"))
        );
        assert_eq!(parsed.operands, args(&["a.doge"]));
        let attached = run(&["build", "-oout"]);
        assert_eq!(attached.value(&commands::OUTPUT), Some(OsStr::new("out")));
    }

    #[test]
    fn a_repeated_option_is_refused() {
        assert!(problem(&["build", "-oout", "--output=x"]).contains("-o/--output is given twice"));
    }

    #[test]
    fn bark_forwards_everything_after_the_script_and_drops_one_separator() {
        let parsed = run(&["bark", "--locked", "s.doge", "--", "--flag", "--"]);
        assert!(parsed.has(&commands::LOCKED));
        assert_eq!(parsed.operands, args(&["s.doge"]));
        assert_eq!(parsed.forwarded, args(&["--flag", "--"]));
        let parsed = run(&["bark", "--", "-odd.doge", "-x"]);
        assert_eq!(parsed.operands, args(&["-odd.doge"]));
        assert_eq!(parsed.forwarded, args(&["-x"]));
        assert_eq!(run(&["bark", "-"]).operands, args(&["-"]));
    }

    #[test]
    fn help_and_version_win_wherever_they_appear() {
        assert!(
            matches!(parse(&args(&["new", "--help"])), Ok(Invocation::Help(Some(c))) if c.name == "new")
        );
        assert!(matches!(parse(&args(&["-h"])), Ok(Invocation::Help(None))));
        assert_eq!(run(&["help", "fmt"]).operands, args(&["fmt"]));
        assert!(matches!(parse(&args(&["-V"])), Ok(Invocation::Version)));
        assert!(matches!(
            parse(&args(&["--color", "never"])),
            Ok(Invocation::Bare)
        ));
        let parsed = run(&["bark", "s.doge", "--help"]);
        assert_eq!(parsed.forwarded, args(&["--help"]));
    }

    #[test]
    fn unknown_names_get_a_suggestion() {
        assert!(problem(&["barc"]).contains("did you mean doge bark?"));
        assert!(problem(&["tset"]).contains("did you mean doge test?"));
        assert!(problem(&["hello.doge"]).contains("run a script with doge bark hello.doge"));
        assert!(problem(&["check", "--fomat", "json"]).contains("did you mean --format?"));
        assert!(problem(&["check", "--format", "jsno"]).contains("did you mean --format json?"));
        assert!(problem(&["cache", "clen"]).contains("did you mean doge cache clean?"));
        let help = lookup_command(OsStr::new("fnt"))
            .err()
            .map(|err| err.render());
        assert!(help.is_some_and(|text| text.contains("did you mean doge fmt?")));
        let unrelated = problem(&["check", "--zzzzzz"]);
        assert!(!unrelated.contains("did you mean"), "{unrelated}");
        assert!(
            !problem(&["check", "--as"]).contains("--ast"),
            "hidden flags are never suggested"
        );
    }

    #[test]
    fn operand_counts_follow_the_table() {
        assert!(problem(&["new"]).contains("doge new needs <name>"));
        assert!(problem(&["build", "a.doge", "b.doge"]).contains("got another: b.doge"));
        assert!(problem(&["repl", "x"]).contains("doge repl takes no arguments"));
        assert!(problem(&["check", "--locked=yes"]).contains("--locked takes no value"));
        assert!(problem(&["build", "-o"]).contains("needs a value"));
        assert_eq!(run(&["fmt", "a", "b", "--check"]).operands.len(), 2);
        assert_eq!(run(&["fmt", "--", "--check"]).operands, args(&["--check"]));
    }

    #[test]
    fn every_problem_names_the_usage_line() {
        let text = problem(&["check", "--fomat"]);
        assert!(text.starts_with(USAGE_HEADLINE), "{text}");
        assert!(
            text.contains("usage: doge check [options] [script.doge]"),
            "{text}"
        );
    }

    #[test]
    fn distance_counts_a_swap_as_one_edit() {
        assert_eq!(distance("test", "test"), 0);
        assert_eq!(distance("tset", "test"), 1);
        assert_eq!(distance("fomat", "format"), 1);
        assert_eq!(distance("", "abc"), 3);
    }
}
