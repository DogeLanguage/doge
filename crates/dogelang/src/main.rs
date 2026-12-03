mod build;
mod cache;
mod cache_gc;
mod cargo_failure;
mod deps;
mod file_lock;
mod fnv;
mod git;
mod lockfile;
mod new;
mod paths;
mod repl;
mod runtime_hash;
mod rust_version;
mod script_crate;
#[cfg(test)]
mod script_lock;
mod signal;
mod test;

use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use deps::Located;
use doge_compiler::{DependencyMap, Diagnostic, Diagnostics, Program};
use doge_runtime::on_big_stack;

const EXIT_OK: u8 = 0;
const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;

#[rustfmt::skip]
const USAGE: &str = "such usage: doge <new|bark|build|check|fmt|test|lsp|repl|update|cache|explain> [args]";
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

fn main() -> ExitCode {
    doge_runtime::report_panics_as_bugs();
    #[cfg(debug_assertions)]
    if std::env::var_os(TEST_PANIC_ENV).is_some() {
        return on_big_stack(|| -> ExitCode { panic!("compiler bug: forced by {TEST_PANIC_ENV}") })
            .unwrap_or_else(|code| code);
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let outcome = match args.as_slice() {
        [cmd, name] if cmd == "new" => Ok(new::run(&name.to_string_lossy())),
        [cmd, rest @ ..] if cmd == "bark" => run_bark(rest),
        [cmd, rest @ ..] if cmd == "build" => run_build(rest),
        [cmd, rest @ ..] if cmd == "check" => run_check(rest),
        [cmd, path] if cmd == "fmt" => {
            let path = path.to_string_lossy().into_owned();
            front_end(move || run_fmt(&path, false))
        }
        [cmd, flag, path] if cmd == "fmt" && flag == "--check" => {
            let path = path.to_string_lossy().into_owned();
            front_end(move || run_fmt(&path, true))
        }
        [cmd, code] if cmd == "explain" => Ok(run_explain(&code.to_string_lossy())),
        [cmd, rest @ ..] if cmd == "test" => run_test(rest),
        [cmd] if cmd == "lsp" => Ok(run_lsp()),
        // LSP clients append `--stdio` when they spawn a server over stdio; the VS
        // Code extension's client always does.
        [cmd, flag] if cmd == "lsp" && flag == "--stdio" => Ok(run_lsp()),
        [cmd] if cmd == "repl" => on_big_stack(repl::run),
        [cmd, rest @ ..] if cmd == "update" => run_update(rest),
        [cmd, rest @ ..] if cmd == "cache" => run_cache(rest),
        [] => on_big_stack(repl::run),
        _ => Err(usage(None)),
    };
    outcome.unwrap_or_else(|code| code)
}

/// The usage line, after what was wrong with the arguments when there is a reason.
fn usage(problem: Option<String>) -> ExitCode {
    if let Some(problem) = problem {
        eprintln!("{problem}");
    }
    eprintln!("{USAGE}");
    ExitCode::from(EXIT_USAGE)
}

/// Every command that reads Doge source runs on a big stack, so input nested up
/// to the parser's limit is reported, never a stack overflow.
fn front_end(
    run: impl FnOnce() -> Result<ExitCode, ExitCode> + Send + 'static,
) -> Result<ExitCode, ExitCode> {
    on_big_stack(run)?
}

const LOCKED: &str = "--locked";
const OUTPUT: &str = "-o";
const TARGET: &str = "--target";
const FORMAT: &str = "--format";
const DENY_WARNINGS: &str = "--deny-warnings";

/// A command's options and its script path.
#[derive(Default)]
struct Options {
    output: Option<PathBuf>,
    target: Option<String>,
    /// `--format json`: diagnostics print as JSON lines on stdout.
    json: bool,
    /// `--deny-warnings`: a warning fails the command.
    deny_warnings: bool,
    path: Option<PathBuf>,
    /// After the script path, for `bark`: the script's own arguments.
    rest: Vec<OsString>,
}

/// Reads the options `allowed` lists, in any order, around at most one script
/// path. A long option's value follows it or an `=` (`--format=json`). With
/// `forward`, everything after the path is the script's (so `bark` options go
/// before the path). `--locked` takes effect for the whole run.
fn parse_options(
    command: &str,
    args: &[OsString],
    allowed: &[&str],
    forward: bool,
) -> Result<Options, ExitCode> {
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let Some(text) = arg
            .to_str()
            .filter(|text| text.starts_with('-') && text.len() > 1)
        else {
            if options.path.is_some() {
                return Err(usage(Some(format!(
                    "doge {command} takes one script path, got a second: {}",
                    arg.to_string_lossy()
                ))));
            }
            options.path = Some(PathBuf::from(arg));
            if forward {
                options.rest = args.cloned().collect();
                break;
            }
            continue;
        };
        let (flag, inline) = match text.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            _ => (text, None),
        };
        if !allowed.contains(&flag) {
            return Err(usage(Some(format!("doge {command} has no option {flag}"))));
        }
        if flag == LOCKED {
            if inline.is_some() {
                return Err(usage(Some(format!(
                    "doge {command} {LOCKED} takes no value"
                ))));
            }
            deps::require_locked();
            continue;
        }
        if flag == DENY_WARNINGS && inline.is_none() {
            options.deny_warnings = true;
            continue;
        }
        let value = match inline {
            Some(value) => OsString::from(value),
            None => args
                .next()
                .cloned()
                .ok_or_else(|| usage(Some(format!("doge {command} {flag} needs a value"))))?,
        };
        if flag == OUTPUT {
            options.output = Some(PathBuf::from(value));
        } else if flag == TARGET {
            let triple = value.to_str().ok_or_else(|| {
                usage(Some(format!("doge {command} {TARGET} needs a target name")))
            })?;
            options.target = Some(triple.to_string());
        } else {
            options.json = match value.to_str() {
                Some("json") => true,
                Some("text") => false,
                _ => {
                    return Err(usage(Some(format!(
                        "doge {command} {FORMAT} takes text or json"
                    ))))
                }
            };
        }
    }
    Ok(options)
}

fn run_bark(args: &[OsString]) -> Result<ExitCode, ExitCode> {
    let options = parse_options("bark", args, &[LOCKED], true)?;
    front_end(move || bark_script(options))
}

fn bark_script(options: Options) -> Result<ExitCode, ExitCode> {
    let located = reported(deps::locate(options.path.as_deref()))?;
    if std::env::var_os(INTERP_ENV).is_some() {
        let args = options.rest;
        return on_big_stack(move || run_interpreted(located, args));
    }
    let binary = build_binary(located, None)?;
    let code = reported(build::spawn(&binary, &options.rest))?;
    Ok(ExitCode::from(code))
}

fn run_build(args: &[OsString]) -> Result<ExitCode, ExitCode> {
    let options = parse_options("build", args, &[LOCKED, OUTPUT, TARGET], false)?;
    front_end(move || build_script(options))
}

fn build_script(options: Options) -> Result<ExitCode, ExitCode> {
    let located = reported(deps::locate(options.path.as_deref()))?;
    let target = options.target.as_deref();
    let name = format!("{}{}", binary_stem(&located), cache::exe_suffix(target));
    let dest = match options.output {
        Some(dir) if dir.is_dir() => dir.join(&name),
        Some(path) => path,
        None => Path::new(".").join(&name),
    };
    let binary = build_binary(located, target)?;
    reported(build::install_binary(&binary, &dest))?;
    println!("such binary: {}", dest.display());
    Ok(ExitCode::from(EXIT_OK))
}

/// `doge update [alias]`: re-resolve git dependencies into `doge.lock`.
fn run_update(args: &[OsString]) -> Result<ExitCode, ExitCode> {
    let alias = match args {
        [] => None,
        [alias] if !alias.to_string_lossy().starts_with('-') => Some(alias.to_string_lossy()),
        _ => {
            return Err(usage(Some(
                "doge update takes at most one dependency name".into(),
            )))
        }
    };
    reported(deps::update(alias.as_deref()))?;
    Ok(ExitCode::from(EXIT_OK))
}

/// `doge cache clean` empties the build cache; `doge cache dir` prints where it is.
fn run_cache(args: &[OsString]) -> Result<ExitCode, ExitCode> {
    match args {
        [action] if action == "clean" => reported(cache_gc::clean())?,
        [action] if action == "dir" => reported(cache_gc::print_dir())?,
        _ => return Err(usage(Some("doge cache takes clean or dir".into()))),
    }
    Ok(ExitCode::from(EXIT_OK))
}

/// The package name, else the script's stem; never anything but a plain file name,
/// so `doge build` writes inside the current directory.
fn binary_stem(located: &Located) -> String {
    let stem = match &located.package_name {
        Some(name) => Some(name.as_str()),
        None => located.entry.file_stem().and_then(|s| s.to_str()),
    };
    stem.filter(|stem| paths::is_plain_file_name(stem))
        .unwrap_or(DEFAULT_BINARY_STEM)
        .to_string()
}

fn run_check(args: &[OsString]) -> Result<ExitCode, ExitCode> {
    let options = parse_options("check", args, &[LOCKED, FORMAT, DENY_WARNINGS], false)?;
    front_end(move || check_script(options))
}

/// Reports every diagnostic (as text on stderr, or JSON lines on stdout), then
/// fails on an error, or on a warning with `--deny-warnings`.
fn check_script(options: Options) -> Result<ExitCode, ExitCode> {
    let located = reported(deps::locate(options.path.as_deref()))?;
    let entry = located.entry.to_string_lossy().into_owned();
    let source = read_source(&entry)?;
    let (program, diags) =
        match doge_compiler::load_program_with_deps(&entry, &source, located.deps) {
            Ok(program) => {
                let diags = doge_compiler::check_program(&program);
                (Some(program), diags)
            }
            Err(diags) => (None, diags),
        };
    if options.json {
        print!("{}", diags.to_json_lines());
    } else {
        eprint_diagnostics(&diags);
    }
    if diags.has_errors() || (options.deny_warnings && diags.warning_count() > 0) {
        return Ok(ExitCode::from(EXIT_FAILURE));
    }
    if let (Some(program), false) = (program, options.json) {
        print!("{}", doge_compiler::dump(&program.files[0].script));
    }
    Ok(ExitCode::from(EXIT_OK))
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

fn run_test(args: &[OsString]) -> Result<ExitCode, ExitCode> {
    let options = parse_options("test", args, &[LOCKED], false)?;
    let path = options
        .path
        .ok_or_else(|| usage(Some("doge test needs a test file or directory".into())))?;
    let path = path.to_string_lossy().into_owned();
    on_big_stack(move || test::run_test(&path))
}

fn run_interpreted(located: Located, args: Vec<OsString>) -> ExitCode {
    // So `env.args()` sees the same list the compiled program's `main` would.
    doge_runtime::set_script_args(doge_runtime::script_args(args));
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

fn build_binary(located: Located, target: Option<&str>) -> Result<PathBuf, ExitCode> {
    let program = load_checked(&located.entry, located.deps)?;
    reported(build::ensure_binary(&build::Request {
        generated: &doge_compiler::generate_program(&program),
        features: &script_crate::runtime_features(&program),
        target,
    }))
}

fn load_checked(entry: &Path, deps: DependencyMap) -> Result<Program, ExitCode> {
    let entry = entry.to_string_lossy().into_owned();
    let source = read_source(&entry)?;
    checked_program(&entry, &source, deps)
}

/// Prints every diagnostic itself, warnings included; the `Err` is the exit code.
fn checked_program(entry: &str, source: &str, deps: DependencyMap) -> Result<Program, ExitCode> {
    let program = rendered(doge_compiler::load_program_with_deps(entry, source, deps))?;
    let diags = doge_compiler::check_program(&program);
    eprint_diagnostics(&diags);
    if diags.has_errors() {
        return Err(ExitCode::from(EXIT_FAILURE));
    }
    Ok(program)
}

fn rendered<T>(result: Result<T, Diagnostics>) -> Result<T, ExitCode> {
    result.map_err(|diags| {
        eprint_diagnostics(&diags);
        ExitCode::from(EXIT_FAILURE)
    })
}

/// Every diagnostic, coloured as [`eprint_diagnostic`] colours one.
fn eprint_diagnostics(diags: &Diagnostics) {
    let color = doge_compiler::use_color(std::io::stderr().is_terminal());
    eprint!("{}", diags.render_styled(color));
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

fn read_source(path: &str) -> Result<String, ExitCode> {
    std::fs::read_to_string(path).map_err(|err| {
        eprintln!("{MISSING_FILE_HEADLINE}\n\n  doge cannot read {path}: {err}");
        ExitCode::from(EXIT_FAILURE)
    })
}
