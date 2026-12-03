//! `doge test`: tests run on the tree-walking interpreter, so each test's error is
//! isolated and reported with its own location, and no rustc build is involved.
//! A file's top-level code runs first, then each test function in source order.

mod junit;
mod report;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use doge_compiler::{Program, Stmt};
use doge_interp::Interp;
use doge_runtime::DogeError;

use crate::args::Parsed;
use crate::commands::{FILTER, JUNIT, NOCAPTURE};
use crate::deps::Problem;
use crate::{style, walk, Outcome};

const TEST_PREFIX: &str = "test";
const TEST_FILE_PREFIX: &str = "test_";
const DOGE_EXT: &str = ".doge";
/// The name a failure in a file's top-level code is reported under.
const TOP_LEVEL: &str = "(top level)";

struct Options {
    filter: Option<String>,
    capture: bool,
    junit: Option<PathBuf>,
}

/// Why a test (or a file's top-level code) failed.
struct Failure {
    kind: &'static str,
    message: String,
    /// The failing line with a caret, plain and coloured for the console.
    location: String,
    location_styled: String,
}

struct Case {
    name: String,
    line: u32,
    seconds: f64,
    failure: Option<Failure>,
    output: String,
}

/// One file's results. A file that does not load counts as one failed test.
struct Suite {
    path: String,
    cases: Vec<Case>,
    /// The diagnostic or report of a file that failed to load.
    broken: Option<String>,
    /// Tests the filter left out.
    filtered: usize,
}

pub fn run(parsed: Parsed) -> Outcome {
    crate::lock_if(&parsed);
    let filter = parsed.text(&FILTER).map_err(|usage| usage.report())?;
    let options = Options {
        filter,
        capture: !parsed.has(&NOCAPTURE),
        junit: parsed.value(&JUNIT).map(PathBuf::from),
    };
    let roots: Vec<PathBuf> = parsed.operands.iter().map(PathBuf::from).collect();
    crate::front_end(move || run_suites(roots, options))
}

fn run_suites(roots: Vec<PathBuf>, options: Options) -> Outcome {
    let files = collect_files(roots)?;
    let symbols = report::Symbols::for_stdout();
    let suites: Vec<Suite> = files
        .iter()
        .map(|file| run_file(file, &options, &symbols))
        .collect();
    if let Some(path) = &options.junit {
        crate::reported(junit::write(path, &suites))?;
    }
    report::finish(&suites, options.filter.as_deref(), &symbols)
}

/// Test files under each path (a file is used as it is), or under the project,
/// else `.`, when none is given.
fn collect_files(roots: Vec<PathBuf>) -> Result<Vec<PathBuf>, ExitCode> {
    let roots = if roots.is_empty() {
        vec![walk::default_root()]
    } else {
        roots
    };
    let mut files = Vec::new();
    for root in roots {
        let meta = std::fs::metadata(&root).map_err(|err| {
            style::eprint_report(&crate::unreadable(&root, &err));
            ExitCode::from(crate::EXIT_FAILURE)
        })?;
        if meta.is_dir() {
            files.extend(crate::reported(walk::files_under(&root, &is_test_file))?);
        } else {
            files.push(root);
        }
    }
    Ok(files)
}

fn is_test_file(name: &str) -> bool {
    name.starts_with(TEST_FILE_PREFIX) && name.ends_with(DOGE_EXT)
}

fn run_file(path: &Path, options: &Options, symbols: &report::Symbols) -> Suite {
    let shown = walk::shown(path).display().to_string();
    let mut suite = Suite {
        path: shown.clone(),
        cases: Vec::new(),
        broken: None,
        filtered: 0,
    };
    let program = match load(path, &shown) {
        Ok(program) => program,
        Err(problem) => {
            suite.broken = Some(report::broken_file(problem));
            return suite;
        }
    };
    let tests = test_functions(&program);
    let wanted: Vec<(String, u32)> = tests
        .iter()
        .filter(|(name, _)| {
            options
                .filter
                .as_deref()
                .is_none_or(|text| name.contains(text))
        })
        .cloned()
        .collect();
    suite.filtered = tests.len() - wanted.len();
    if wanted.is_empty() {
        return suite;
    }

    style::emit(&format!("such test: {shown}\n"));
    let program = Arc::new(program);
    let mut interp = Interp::new();
    let started = Instant::now();
    let (setup, output) = captured(options.capture, || interp.run(program.clone()));
    if let Err(err) = setup {
        let failure = failure(&err, &interp, &program);
        symbols.print_result(TOP_LEVEL, false);
        suite.cases.push(Case {
            name: TOP_LEVEL.to_string(),
            line: 1,
            seconds: started.elapsed().as_secs_f64(),
            failure: Some(failure),
            output,
        });
        return suite;
    }

    for (name, line) in wanted {
        let started = Instant::now();
        let (outcome, output) = captured(options.capture, || interp.call_entry_function(&name));
        let failure = outcome.err().map(|err| failure(&err, &interp, &program));
        symbols.print_result(&name, failure.is_none());
        suite.cases.push(Case {
            name,
            line,
            seconds: started.elapsed().as_secs_f64(),
            failure,
            output,
        });
    }
    suite
}

/// Runs `work`, keeping what it prints when `capture` is set; otherwise its
/// output goes straight to stdout and the captured text is empty.
fn captured<T>(capture: bool, work: impl FnOnce() -> T) -> (T, String) {
    if capture {
        let _ = doge_runtime::capture_stdout();
    }
    let result = work();
    if capture {
        return (result, doge_runtime::take_captured_stdout());
    }
    let _ = doge_runtime::flush_stdout();
    (result, String::new())
}

/// The file loaded and checked with its project's dependencies, exactly as
/// `doge bark`/`build`/`check` would: warnings print here and the tests still run.
fn load(path: &Path, shown: &str) -> Result<Program, Problem> {
    let deps = crate::deps::locate(Some(path))?.deps;
    let source = std::fs::read_to_string(path)
        .map_err(|err| Problem::Report(crate::unreadable(path, &err)))?;
    let program = doge_compiler::load_program_with_deps(shown, &source, deps)?;
    let diags = doge_compiler::check_program(&program);
    if diags.has_errors() {
        return Err(diags.into());
    }
    crate::eprint_diagnostics(&diags);
    Ok(program)
}

/// Top-level functions that take no arguments and whose name starts with `test`,
/// with their line, in source order.
fn test_functions(program: &Program) -> Vec<(String, u32)> {
    program.files[0]
        .script
        .stmts
        .iter()
        .filter_map(|stmt| match stmt {
            Stmt::FuncDef {
                name, params, span, ..
            } if name.starts_with(TEST_PREFIX) && params.is_empty() => {
                Some((name.clone(), span.line))
            }
            _ => None,
        })
        .collect()
}

fn failure(err: &DogeError, interp: &Interp, program: &Program) -> Failure {
    let (fid, line) = interp.error_site();
    let file = &program.files[fid];
    let styled = style::color(style::Stream::Stdout);
    Failure {
        kind: err.kind.as_str(),
        message: err.message.clone(),
        location: doge_compiler::render_source_line(&file.path, &file.source, line, false),
        location_styled: doge_compiler::render_source_line(&file.path, &file.source, line, styled),
    }
}
