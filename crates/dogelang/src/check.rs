//! `doge check`: the front end alone, on one script, stdin, or every `.doge` file
//! under the paths given. Silent when everything is clean, like a compiler: every
//! error and warning prints (text on stderr, or JSON lines on stdout), each once
//! however many checked scripts import its file, and an error, or a warning under
//! `--deny-warnings`, fails. `--ast` prints one script's syntax tree, for
//! debugging the parser.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use doge_compiler::Diagnostic;

use crate::args::Parsed;
use crate::commands::{AST, DENY_WARNINGS, FORMAT};
use crate::{walk, Outcome, Script, EXIT_FAILURE, EXIT_OK, STDIN_OPERAND};

#[derive(Clone, Copy)]
struct Options {
    json: bool,
    ast: bool,
    deny_warnings: bool,
}

pub fn run(parsed: Parsed) -> Outcome {
    crate::lock_if(&parsed);
    let options = Options {
        json: parsed.value(&FORMAT).is_some_and(|format| format == "json"),
        ast: parsed.has(&AST),
        deny_warnings: parsed.has(&DENY_WARNINGS),
    };
    let operands = parsed.operands.clone();
    let stdin = operands.iter().any(|operand| operand == STDIN_OPERAND);
    if stdin && operands.len() > 1 {
        return Err(parsed
            .usage_error("- checks stdin, so it takes no other paths")
            .report());
    }
    let one_script = match operands.as_slice() {
        [] => true,
        [operand] => !Path::new(operand).is_dir(),
        _ => false,
    };
    if options.ast && !one_script {
        return Err(parsed
            .usage_error("--ast prints the syntax tree of one script, so name one file")
            .report());
    }
    crate::front_end(move || {
        if one_script {
            check_script(operands.first(), options)
        } else {
            check_paths(operands, options)
        }
    })
}

/// One script: the path given, stdin, or the project's entry.
fn check_script(operand: Option<&OsString>, options: Options) -> Outcome {
    let script = crate::load_script(operand.map(OsString::as_os_str), options.json)?;
    let mut tally = Tally::new(options);
    if let Some(program) = tally.check(script) {
        if options.ast && !tally.failed {
            print!("{}", doge_compiler::dump(&program.files[0].script));
        }
    }
    tally.outcome()
}

/// Every `.doge` file the paths name, as `doge fmt` finds them.
fn check_paths(operands: Vec<OsString>, options: Options) -> Outcome {
    let roots = operands.iter().map(PathBuf::from).collect();
    let collected = walk::collect(roots, &|name| name.ends_with(walk::DOGE_EXT));
    walk::warn_empty(&collected.empty);
    let mut tally = Tally::new(options);
    tally.failed = collected.failed;
    for file in &collected.files {
        let shown = walk::shown(file);
        match crate::load_script(Some(shown.as_os_str()), options.json) {
            Ok(script) => {
                tally.check(script);
            }
            Err(_) => tally.failed = true,
        }
    }
    tally.outcome()
}

/// What the scripts checked so far reported.
struct Tally {
    options: Options,
    failed: bool,
    /// Each diagnostic already reported, by canonical file, code, and range.
    reported: HashSet<(PathBuf, &'static str, u32, u32)>,
    canonical: HashMap<String, PathBuf>,
}

impl Tally {
    fn new(options: Options) -> Tally {
        Tally {
            options,
            failed: false,
            reported: HashSet::new(),
            canonical: HashMap::new(),
        }
    }

    /// Loads and checks one script, reporting what was not reported before; the
    /// program when it loaded.
    fn check(&mut self, script: Script) -> Option<doge_compiler::Program> {
        let entry = script.entry();
        let (program, mut diags) = match doge_compiler::load_program_with_deps(
            &entry,
            &script.source,
            script.located.deps,
        ) {
            Ok(program) => {
                let diags = doge_compiler::check_program(&program);
                (Some(program), diags)
            }
            Err(diags) => (None, diags),
        };
        diags.retain(|diag| self.first_report(diag));
        if self.options.json {
            print!("{}", diags.to_json_lines());
        } else {
            crate::eprint_diagnostics(&diags);
        }
        if diags.has_errors() || (self.options.deny_warnings && diags.warning_count() > 0) {
            self.failed = true;
        }
        program
    }

    fn first_report(&mut self, diag: &Diagnostic) -> bool {
        let file = self
            .canonical
            .entry(diag.path.clone())
            .or_insert_with(|| {
                std::fs::canonicalize(&diag.path).unwrap_or_else(|_| PathBuf::from(&diag.path))
            })
            .clone();
        self.reported
            .insert((file, diag.code.id, diag.span.start, diag.span.end))
    }

    fn outcome(&self) -> Outcome {
        if self.failed {
            Err(ExitCode::from(EXIT_FAILURE))
        } else {
            Ok(ExitCode::from(EXIT_OK))
        }
    }
}
