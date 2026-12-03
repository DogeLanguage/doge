//! `doge fmt`: formats files and directories in place, stdin to stdout, or only
//! reports (`--check`, `--diff`). A file is rewritten only when formatting
//! changes it, and then whole, through a temporary file renamed over it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::args::Parsed;
use crate::commands::{CHECK, DIFF};
use crate::style::{self, Painter, Stream};
use crate::{walk, Outcome, EXIT_FAILURE, EXIT_OK, STDIN_NAME, STDIN_OPERAND};

const UNFORMATTED_HEADLINE: &str = "very messy. much unformatted.";
const DOGE_EXT: &str = ".doge";

/// What to do with a file formatting would change.
#[derive(Clone, Copy)]
struct Mode {
    /// `--check` or `--diff`: change nothing on disk.
    report_only: bool,
    diff: bool,
}

pub fn run(parsed: Parsed) -> Outcome {
    let mode = Mode {
        report_only: parsed.has(&CHECK) || parsed.has(&DIFF),
        diff: parsed.has(&DIFF),
    };
    let stdin = parsed
        .operands
        .iter()
        .any(|operand| operand == STDIN_OPERAND);
    if stdin && parsed.operands.len() > 1 {
        return Err(parsed
            .usage_error("- formats stdin, so it takes no other paths")
            .report());
    }
    let roots: Vec<PathBuf> = parsed.operands.iter().map(PathBuf::from).collect();
    crate::front_end(move || {
        if stdin {
            format_stdin(mode)
        } else {
            format_paths(roots, mode)
        }
    })
}

/// Formatted source to stdout, or with `--check`/`--diff` only the verdict.
fn format_stdin(mode: Mode) -> Outcome {
    let source = crate::read_stdin()?;
    let formatted = crate::rendered(doge_compiler::format(STDIN_NAME, &source))?;
    if !mode.report_only {
        style::emit(&formatted);
        return Ok(ExitCode::from(EXIT_OK));
    }
    if formatted == source {
        return Ok(ExitCode::from(EXIT_OK));
    }
    if mode.diff {
        let painter = Painter::new(Stream::Stdout);
        style::emit(&crate::diff::unified(
            STDIN_NAME, &source, &formatted, painter,
        ));
    }
    report_unformatted(&[STDIN_NAME.to_string()]);
    Err(ExitCode::from(EXIT_FAILURE))
}

fn format_paths(roots: Vec<PathBuf>, mode: Mode) -> Outcome {
    let (files, mut failed) = collect(roots);
    let mut unformatted = Vec::new();
    for file in &files {
        let shown = walk::shown(file).display().to_string();
        match format_file(file, &shown, mode) {
            Ok(false) => {}
            Ok(true) => unformatted.push(shown),
            Err(()) => failed = true,
        }
    }
    if !unformatted.is_empty() {
        report_unformatted(&unformatted);
    }
    if failed || !unformatted.is_empty() {
        return Err(ExitCode::from(EXIT_FAILURE));
    }
    Ok(ExitCode::from(EXIT_OK))
}

/// The files to format, each once: given files as they are, directories
/// searched for `*.doge`, and the project (else `.`) when nothing is given.
/// Also whether any path could not be read, which was reported.
fn collect(roots: Vec<PathBuf>) -> (Vec<PathBuf>, bool) {
    let roots = if roots.is_empty() {
        vec![walk::default_root()]
    } else {
        roots
    };
    let mut files = Vec::new();
    let mut failed = false;
    for root in &roots {
        match std::fs::metadata(root) {
            Ok(meta) if meta.is_dir() => {
                match walk::files_under(root, &|name| name.ends_with(DOGE_EXT)) {
                    Ok(found) => files.extend(found),
                    Err(report) => {
                        style::eprint_report(&report);
                        failed = true;
                    }
                }
            }
            Ok(_) => files.push(root.clone()),
            Err(err) => {
                style::eprint_report(&crate::unreadable(root, &err));
                failed = true;
            }
        }
    }
    let mut seen = BTreeSet::new();
    files.retain(|file| seen.insert(std::fs::canonicalize(file).unwrap_or_else(|_| file.clone())));
    (files, failed)
}

/// `Ok(true)` when the file needs formatting and `--check`/`--diff` left it;
/// `Err` once the problem is reported.
fn format_file(file: &Path, shown: &str, mode: Mode) -> Result<bool, ()> {
    let source = std::fs::read_to_string(file).map_err(|err| {
        style::eprint_report(&crate::unreadable(file, &err));
    })?;
    let formatted = doge_compiler::format(shown, &source).map_err(|diags| {
        crate::eprint_diagnostics(&diags);
    })?;
    if formatted == source {
        return Ok(false);
    }
    if mode.diff {
        let painter = Painter::new(Stream::Stdout);
        style::emit(&crate::diff::unified(shown, &source, &formatted, painter));
    }
    if mode.report_only {
        return Ok(true);
    }
    replace(file, &formatted).map_err(|err| {
        style::eprint_report(&format!(
            "very disk. much sad.\n\n  doge could not write {shown}: {}\n\n\
             such fix: check that the file and its directory are writable",
            doge_runtime::os_problem(&err)
        ));
    })?;
    style::emit(&format!("such format: {shown}\n"));
    Ok(false)
}

/// Rewrites the file a path names (through a symbolic link, which stays), with
/// its permissions.
fn replace(file: &Path, formatted: &str) -> std::io::Result<()> {
    let target = std::fs::canonicalize(file)?;
    let permissions = std::fs::metadata(&target)?.permissions();
    crate::atomic_write::write(&target, formatted.as_bytes(), Some(permissions))
}

fn report_unformatted(files: &[String]) {
    let report = match files {
        [file] if file == STDIN_NAME => format!(
            "{UNFORMATTED_HEADLINE}\n\n  the source on stdin needs formatting\n\n\
             such fix: pipe it through doge fmt - to get it formatted"
        ),
        [file] => format!(
            "{UNFORMATTED_HEADLINE}\n\n  {file} needs formatting\n\nsuch fix: run doge fmt {file}"
        ),
        _ => format!(
            "{UNFORMATTED_HEADLINE}\n\n  {} files need formatting:\n{}\nsuch fix: run doge fmt to rewrite them",
            files.len(),
            files
                .iter()
                .map(|file| format!("    {file}\n"))
                .collect::<String>()
        ),
    };
    style::eprint_report(&report);
}
