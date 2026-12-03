mod build;
mod cache;
mod deps;
mod fnv;
mod new;
mod repl;
#[cfg(test)]
mod runtime_hash;
mod rust_version;
#[cfg(test)]
mod script_lock;
mod test;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use deps::Located;
use doge_compiler::{DependencyMap, Diagnostic, Program};

const EXIT_OK: u8 = 0;
const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;

const USAGE: &str = "such usage: doge <new|bark|build|check|fmt|test|explain|lsp|repl> [args]";
const LSP_ERROR_HEADLINE: &str = "very server. much broken.";
const MISSING_FILE_HEADLINE: &str = "very missing. much file.";
const UNFORMATTED_HEADLINE: &str = "very messy. much unformatted.";
const UNKNOWN_CODE_HEADLINE: &str = "very code. much unknown.";
/// For a script path with no usable stem, such as `.doge`.
const DEFAULT_BINARY_STEM: &str = "doge_program";
/// When set, `doge bark` runs the script through the tree-walking interpreter
/// instead of compiling it, so the examples parity suite can prove the two engines
/// agree. Not a user-facing flag.
const INTERP_ENV: &str = "DOGE_INTERP";
/// Debug builds only: when set, `doge` panics on its worker thread right after
/// installing the bug-report hook, so a test can see exactly what a user would.
#[cfg(debug_assertions)]
const TEST_PANIC_ENV: &str = "DOGE_TEST_PANIC";
/// The exit code of a process that panicked, kept when the panic happens on a
/// worker thread whose bug report the hook has already printed.
const EXIT_PANIC: u8 = 101;
const NO_THREAD_HEADLINE: &str = "very thread. much refuse.";

fn main() -> ExitCode {
    doge_runtime::report_panics_as_bugs();
    #[cfg(debug_assertions)]
    if std::env::var_os(TEST_PANIC_ENV).is_some() {
        return on_big_stack(|| -> ExitCode { panic!("compiler bug: forced by {TEST_PANIC_ENV}") })
            .unwrap_or_else(|code| code);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = match args.as_slice() {
        [cmd, name] if cmd == "new" => Ok(new::run(name)),
        [cmd, rest @ ..] if cmd == "bark" && !rest.is_empty() => {
            let (path, rest) = (rest[0].clone(), rest[1..].to_vec());
            front_end(move || run_bark(Some(&path), &rest))
        }
        [cmd] if cmd == "bark" => front_end(|| run_bark(None, &[])),
        [cmd, path] if cmd == "build" => {
            let path = path.clone();
            front_end(move || run_build(Some(&path)))
        }
        [cmd] if cmd == "build" => front_end(|| run_build(None)),
        [cmd, rest @ ..] if cmd == "check" => match check_args(rest) {
            Some((path, json)) => front_end(move || run_check(path.as_deref(), json)),
            None => usage(),
        },
        [cmd, path] if cmd == "fmt" => {
            let path = path.clone();
            front_end(move || run_fmt(&path, false))
        }
        [cmd, flag, path] if cmd == "fmt" && flag == "--check" => {
            let path = path.clone();
            front_end(move || run_fmt(&path, true))
        }
        [cmd, code] if cmd == "explain" => Ok(run_explain(code)),
        [cmd, path] if cmd == "test" => {
            let path = path.to_string();
            on_big_stack(move || test::run_test(&path))
        }
        [cmd] if cmd == "lsp" => Ok(run_lsp()),
        // LSP clients append `--stdio` when they spawn a server over stdio; the VS
        // Code extension's client always does.
        [cmd, flag] if cmd == "lsp" && flag == "--stdio" => Ok(run_lsp()),
        [cmd] if cmd == "repl" => on_big_stack(repl::run),
        [] => on_big_stack(repl::run),
        _ => usage(),
    };
    outcome.unwrap_or_else(|code| code)
}

fn usage() -> Result<ExitCode, ExitCode> {
    eprintln!("{USAGE}");
    Ok(ExitCode::from(EXIT_USAGE))
}

/// Every command that reads Doge source runs on a big stack, so input nested up
/// to the parser's limit is reported, never a stack overflow.
fn front_end(
    run: impl FnOnce() -> Result<ExitCode, ExitCode> + Send + 'static,
) -> Result<ExitCode, ExitCode> {
    on_big_stack(run)?
}

/// `doge check [--format text|json] [script.doge]`: the script path, if any, and
/// whether diagnostics print as JSON. `None` for anything else.
fn check_args(args: &[String]) -> Option<(Option<String>, bool)> {
    let mut json = false;
    let mut path = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let format = match arg.strip_prefix("--format") {
            Some("") => rest.next().map(String::as_str),
            Some(value) => value.strip_prefix('='),
            None if path.is_none() => {
                path = Some(arg.clone());
                continue;
            }
            None => return None,
        };
        json = match format {
            Some("json") => true,
            Some("text") => false,
            _ => return None,
        };
    }
    Some((path, json))
}

fn run_bark(path: Option<&str>, args: &[String]) -> Result<ExitCode, ExitCode> {
    let located = reported(deps::locate(path))?;
    if std::env::var_os(INTERP_ENV).is_some() {
        let args = args.to_vec();
        return on_big_stack(move || run_interpreted(located, args));
    }
    let binary = build_binary(located)?;
    let code = reported(build::spawn(&binary, args))?;
    Ok(ExitCode::from(code as u8))
}

fn run_build(path: Option<&str>) -> Result<ExitCode, ExitCode> {
    let located = reported(deps::locate(path))?;
    let stem = binary_stem(&located);
    let binary = build_binary(located)?;
    reported(build::copy_to_cwd(&binary, &stem))?;
    println!("such binary: ./{stem}");
    Ok(ExitCode::from(EXIT_OK))
}

fn binary_stem(located: &Located) -> String {
    if let Some(name) = &located.package_name {
        return name.clone();
    }
    located
        .entry
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(DEFAULT_BINARY_STEM)
        .to_string()
}

fn run_check(path: Option<&str>, json: bool) -> Result<ExitCode, ExitCode> {
    let located = reported(deps::locate(path))?;
    if !json {
        let program = load_checked(&located.entry, located.deps)?;
        print!("{}", doge_compiler::dump(&program.files[0].script));
        return Ok(ExitCode::from(EXIT_OK));
    }
    let entry = located.entry.to_string_lossy().into_owned();
    let source = read_source(&entry)?;
    let checked = doge_compiler::load_program_with_deps(&entry, &source, located.deps)
        .and_then(|program| doge_compiler::check_program(&program));
    match checked {
        Ok(()) => Ok(ExitCode::from(EXIT_OK)),
        Err(diag) => {
            println!("{}", diag.to_json());
            Ok(ExitCode::from(EXIT_FAILURE))
        }
    }
}

/// `doge explain <code>`: the error index entry for a diagnostic code (`E0301`)
/// or a runtime error kind (`ValueError`).
fn run_explain(code: &str) -> ExitCode {
    match doge_compiler::explain(code) {
        Some(entry) => {
            print!("{entry}");
            ExitCode::from(EXIT_OK)
        }
        None => {
            eprintln!(
                "{UNKNOWN_CODE_HEADLINE}\n\n  doge has no error code or kind named {code}\n\n\
                 such fix: copy the code from the error's first line, like doge explain E0301, \
                 or name a runtime kind, like doge explain ValueError"
            );
            ExitCode::from(EXIT_FAILURE)
        }
    }
}

fn run_fmt(path: &str, check: bool) -> Result<ExitCode, ExitCode> {
    let source = read_source(path)?;
    let formatted = rendered(doge_compiler::format(path, &source))?;

    if check {
        if formatted == source {
            return Ok(ExitCode::from(EXIT_OK));
        }
        eprintln!("{UNFORMATTED_HEADLINE}\n\n  {path} needs formatting: run doge fmt {path}");
        return Ok(ExitCode::from(EXIT_FAILURE));
    }

    if formatted == source {
        return Ok(ExitCode::from(EXIT_OK));
    }
    match std::fs::write(path, &formatted) {
        Ok(()) => {
            println!("such format: {path}");
            Ok(ExitCode::from(EXIT_OK))
        }
        Err(err) => {
            eprintln!("very disk. much sad.\n\n  doge could not write {path}: {err}");
            Ok(ExitCode::from(EXIT_FAILURE))
        }
    }
}

fn run_lsp() -> ExitCode {
    match doge_lsp::run_stdio() {
        Ok(()) => ExitCode::from(EXIT_OK),
        Err(err) => {
            eprintln!("{LSP_ERROR_HEADLINE}\n\n  the doge language server stopped: {err}");
            ExitCode::from(EXIT_FAILURE)
        }
    }
}

fn run_interpreted(located: Located, args: Vec<String>) -> ExitCode {
    // So `env.args()` sees the same list the compiled program's `main` would.
    doge_runtime::set_script_args(args);
    let program = match load_checked(&located.entry, located.deps) {
        Ok(program) => program,
        Err(code) => return code,
    };
    let program = std::sync::Arc::new(program);
    let mut interp = doge_interp::Interp::new();
    let result = interp.run(program.clone());
    let (fid, line) = interp.error_site();
    let file = &program.files[fid];
    let lines = doge_compiler::split_source_lines(&file.source);
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    doge_runtime::finish_run(result, &file.path, &lines, line)
}

fn build_binary(located: Located) -> Result<PathBuf, ExitCode> {
    let program = load_checked(&located.entry, located.deps)?;
    reported(build::ensure_binary(&doge_compiler::generate_program(
        &program,
    )))
}

fn load_checked(entry: &Path, deps: DependencyMap) -> Result<Program, ExitCode> {
    let entry = entry.to_string_lossy().into_owned();
    let source = read_source(&entry)?;
    checked_program(&entry, &source, deps)
}

/// Prints any diagnostic itself; the `Err` is the exit code.
fn checked_program(entry: &str, source: &str, deps: DependencyMap) -> Result<Program, ExitCode> {
    let program = rendered(doge_compiler::load_program_with_deps(entry, source, deps))?;
    rendered(doge_compiler::check_program(&program))?;
    Ok(program)
}

fn rendered<T>(result: Result<T, Diagnostic>) -> Result<T, ExitCode> {
    result.map_err(|diag| {
        eprint_diagnostic(&diag);
        ExitCode::from(EXIT_FAILURE)
    })
}

/// Coloured when stderr is a terminal (see [`doge_compiler::use_color`]).
fn eprint_diagnostic(diag: &Diagnostic) {
    let color = doge_compiler::use_color(std::io::stderr().is_terminal());
    eprint!("{}", diag.render_styled(color));
}

fn reported<T>(result: Result<T, String>) -> Result<T, ExitCode> {
    result.map_err(|message| {
        eprintln!("{message}");
        ExitCode::from(EXIT_FAILURE)
    })
}

/// One Doge call nests several Rust frames in the interpreter, so a deep but
/// within-limit recursion needs far more than the default stack; the big stack
/// makes the catchable recursion limit, never a stack overflow, stop runaway
/// recursion. The `Rc`-based interpreter never leaves the thread. A panic inside
/// has already been reported by the panic hook, so it only sets the exit code.
fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, ExitCode> {
    let worker = std::thread::Builder::new()
        .stack_size(doge_runtime::BIG_STACK_BYTES)
        .spawn(f)
        .map_err(|err| {
            eprintln!(
                "{NO_THREAD_HEADLINE}\n\n  \
                 doge could not start its interpreter thread: {err}\n\n\
                 such fix: free some memory or raise the process/thread limit (ulimit -u), then try again"
            );
            ExitCode::from(EXIT_FAILURE)
        })?;
    worker.join().map_err(|_| ExitCode::from(EXIT_PANIC))
}

fn read_source(path: &str) -> Result<String, ExitCode> {
    std::fs::read_to_string(path).map_err(|err| {
        eprintln!("{MISSING_FILE_HEADLINE}\n\n  doge cannot read {path}: {err}");
        ExitCode::from(EXIT_FAILURE)
    })
}
