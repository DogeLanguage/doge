mod args;
mod atomic_write;
mod build;
mod cache;
mod cache_gc;
mod cargo_failure;
mod commands;
mod deps;
mod diff;
mod file_lock;
mod fnv;
mod format;
mod git;
mod help;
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
mod style;
mod test;
mod walk;

use std::ffi::{OsStr, OsString};
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use args::{Invocation, Parsed};
use commands::{AST, DENY_WARNINGS, FORMAT, LOCKED, OUTPUT, TARGET};
use deps::{Located, Problem};
use doge_compiler::{DependencyMap, Diagnostic, Diagnostics, Program, MANIFEST_NAME};
use doge_runtime::on_big_stack;

const EXIT_OK: u8 = 0;
const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;

const LSP_ERROR_HEADLINE: &str = "very server. much broken.";
const MISSING_FILE_HEADLINE: &str = "very missing. much file.";
const UNKNOWN_CODE_HEADLINE: &str = "very code. much unknown.";
/// For a script path with no usable stem, such as `.doge`.
const DEFAULT_BINARY_STEM: &str = "doge_program";
/// The operand that names stdin, and the name a script read from it goes by.
const STDIN_OPERAND: &str = "-";
const STDIN_NAME: &str = "<stdin>";
/// When set, `doge bark` runs the script through the tree-walking interpreter
/// instead of compiling it, so the examples parity suite can prove the two engines
/// agree. Not a user-facing flag.
const INTERP_ENV: &str = "DOGE_INTERP";
/// Debug builds only: when set, `doge` panics on its worker thread right after
/// installing the bug-report hook, so a test can see exactly what a user would.
#[cfg(debug_assertions)]
const TEST_PANIC_ENV: &str = "DOGE_TEST_PANIC";

type Outcome = Result<ExitCode, ExitCode>;
type Handler = fn(Parsed) -> Outcome;

fn main() -> ExitCode {
    doge_runtime::report_panics_as_bugs();
    #[cfg(debug_assertions)]
    if std::env::var_os(TEST_PANIC_ENV).is_some() {
        return on_big_stack(|| -> ExitCode { panic!("compiler bug: forced by {TEST_PANIC_ENV}") })
            .unwrap_or_else(|code| code);
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let outcome = match args::parse(&args) {
        Err(usage) => Err(usage.report()),
        Ok(Invocation::Help(command)) => Ok(help::print(command)),
        Ok(Invocation::Version) => Ok(help::print_version()),
        Ok(Invocation::Bare) => run_bare(),
        Ok(Invocation::Run(parsed)) => {
            let name = parsed.command.name;
            let run =
                handler(name).unwrap_or_else(|| panic!("compiler bug: doge {name} has no handler"));
            run(parsed)
        }
    };
    outcome.unwrap_or_else(|code| code)
}

/// The function behind each command in [`commands::COMMANDS`].
fn handler(name: &str) -> Option<Handler> {
    let run: Handler = match name {
        "new" => new::run_new,
        "init" => new::run_init,
        "bark" => run_bark,
        "build" => run_build,
        "check" => run_check,
        "fmt" => format::run,
        "test" => test::run,
        "update" => run_update,
        "cache" => run_cache,
        "explain" => run_explain,
        "lsp" => run_lsp,
        "repl" => |_| on_big_stack(repl::run),
        "help" => run_help,
        _ => return None,
    };
    Some(run)
}

/// `doge` alone: the REPL on a terminal, else the script piped to stdin.
fn run_bare() -> Outcome {
    if std::io::stdin().is_terminal() {
        return on_big_stack(repl::run);
    }
    let stdin = OsString::from(STDIN_OPERAND);
    front_end(move || bark_script(Some(&stdin), Vec::new()))
}

/// Every command that reads Doge source runs on a big stack, so input nested up
/// to the parser's limit is reported, never a stack overflow.
fn front_end(run: impl FnOnce() -> Outcome + Send + 'static) -> Outcome {
    on_big_stack(run)?
}

fn run_help(parsed: Parsed) -> Outcome {
    match parsed.operand(0) {
        Some(name) => {
            let command = args::lookup_command(name).map_err(|usage| usage.report())?;
            Ok(help::print(Some(command)))
        }
        None => Ok(help::print(None)),
    }
}

/// A script and where it was found.
struct Script {
    located: Located,
    source: String,
}

impl Script {
    fn entry(&self) -> String {
        self.located.entry.to_string_lossy().into_owned()
    }
}

/// The script an operand names: a path, `-` for stdin, or the project's entry
/// when there is none. With `json`, a located diagnostic prints as JSON.
fn load_script(operand: Option<&OsStr>, json: bool) -> Result<Script, ExitCode> {
    let from_stdin = operand.is_some_and(|operand| operand == STDIN_OPERAND);
    let located = if from_stdin {
        deps::locate_stdin(STDIN_NAME)
    } else {
        deps::locate(operand.map(Path::new))
    };
    let located = located.map_err(|problem| report_problem(problem, json))?;
    let source = if from_stdin {
        read_stdin()?
    } else {
        read_source(&located.entry)?
    };
    Ok(Script { located, source })
}

fn run_bark(parsed: Parsed) -> Outcome {
    lock_if(&parsed);
    let script = parsed.operands.into_iter().next();
    let forwarded = parsed.forwarded;
    front_end(move || bark_script(script.as_deref(), forwarded))
}

fn bark_script(operand: Option<&OsStr>, args: Vec<OsString>) -> Outcome {
    let script = load_script(operand, false)?;
    if std::env::var_os(INTERP_ENV).is_some() {
        return on_big_stack(move || run_interpreted(script, args));
    }
    let binary = build_binary(script, None)?;
    let code = reported(build::spawn(&binary, &args))?;
    Ok(ExitCode::from(code))
}

fn run_build(parsed: Parsed) -> Outcome {
    lock_if(&parsed);
    let target = parsed.text(&TARGET).map_err(|usage| usage.report())?;
    let output = parsed.value(&OUTPUT).map(PathBuf::from);
    let script = parsed.operands.into_iter().next();
    front_end(move || {
        let script = load_script(script.as_deref(), false)?;
        let name = format!(
            "{}{}",
            binary_stem(&script.located),
            cache::exe_suffix(target.as_deref())
        );
        let dest = match output {
            Some(dir) if dir.is_dir() => dir.join(&name),
            Some(path) => path,
            None => Path::new(".").join(&name),
        };
        let binary = build_binary(script, target.as_deref())?;
        reported(build::install_binary(&binary, &dest))?;
        println!("such binary: {}", dest.display());
        Ok(ExitCode::from(EXIT_OK))
    })
}

/// `doge update [dependency]`: re-resolve git dependencies into `doge.lock`.
fn run_update(parsed: Parsed) -> Outcome {
    let alias = parsed
        .operand(0)
        .map(|alias| alias.to_string_lossy().into_owned());
    deps::update(alias.as_deref()).map_err(|problem| report_problem(problem, false))?;
    Ok(ExitCode::from(EXIT_OK))
}

/// `doge cache clean` empties the build cache; `doge cache dir` prints where it is.
fn run_cache(parsed: Parsed) -> Outcome {
    match parsed.operand(0).and_then(OsStr::to_str) {
        Some("clean") => reported(cache_gc::clean())?,
        _ => reported(cache_gc::print_dir())?,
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

/// Silent when the script is clean, like a compiler: every error and warning
/// prints (text on stderr, or JSON lines on stdout), and an error, or a warning
/// under `--deny-warnings`, fails. `--ast` prints the syntax tree, for debugging
/// the parser.
fn run_check(parsed: Parsed) -> Outcome {
    lock_if(&parsed);
    let json = parsed.value(&FORMAT).is_some_and(|format| format == "json");
    let ast = parsed.has(&AST);
    let deny_warnings = parsed.has(&DENY_WARNINGS);
    let script = parsed.operands.into_iter().next();
    front_end(move || {
        let script = load_script(script.as_deref(), json)?;
        let entry = script.entry();
        let (program, diags) = match doge_compiler::load_program_with_deps(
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
        if json {
            print!("{}", diags.to_json_lines());
        } else {
            eprint_diagnostics(&diags);
        }
        if diags.has_errors() || (deny_warnings && diags.warning_count() > 0) {
            return Err(ExitCode::from(EXIT_FAILURE));
        }
        if let (Some(program), true) = (program, ast) {
            print!("{}", doge_compiler::dump(&program.files[0].script));
        }
        Ok(ExitCode::from(EXIT_OK))
    })
}

/// `doge explain <code>`: the error index entry for a diagnostic code (`E0301`)
/// or a runtime error kind (`ValueError`).
fn run_explain(parsed: Parsed) -> Outcome {
    let code = parsed
        .operand(0)
        .map(|code| code.to_string_lossy().into_owned())
        .unwrap_or_default();
    match doge_compiler::explain(&code) {
        Some(entry) => {
            print!("{entry}");
            Ok(ExitCode::from(EXIT_OK))
        }
        None => {
            style::eprint_report(&format!(
                "{UNKNOWN_CODE_HEADLINE}\n\n  doge has no error code or kind named {code}\n\n\
                 such fix: copy the code from the error's first line, like doge explain E0301, \
                 or name a runtime kind, like doge explain ValueError"
            ));
            Err(ExitCode::from(EXIT_FAILURE))
        }
    }
}

fn run_lsp(_: Parsed) -> Outcome {
    match doge_lsp::run_stdio(std::sync::Arc::new(deps::EditorDependencies)) {
        Ok(()) => Ok(ExitCode::from(EXIT_OK)),
        Err(err) => {
            style::eprint_report(&format!(
                "{LSP_ERROR_HEADLINE}\n\n  the doge language server stopped: {err}"
            ));
            Err(ExitCode::from(EXIT_FAILURE))
        }
    }
}

/// `--locked` holds for the whole run.
fn lock_if(parsed: &Parsed) {
    if parsed.has(&LOCKED) {
        deps::require_locked();
    }
}

fn run_interpreted(script: Script, args: Vec<OsString>) -> ExitCode {
    // So `env.args()` sees the same list the compiled program's `main` would.
    doge_runtime::set_script_args(doge_runtime::script_args(args));
    let entry = script.entry();
    let program = match checked_program(&entry, &script.source, script.located.deps) {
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

fn build_binary(script: Script, target: Option<&str>) -> Result<PathBuf, ExitCode> {
    let program = checked_program(&script.entry(), &script.source, script.located.deps)?;
    reported(build::ensure_binary(&build::Request {
        generated: &doge_compiler::generate_program(&program),
        features: &script_crate::runtime_features(&program),
        target,
    }))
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
    eprint!(
        "{}",
        diags.render_styled(style::color(style::Stream::Stderr))
    );
}

/// Coloured as `--color` and the terminal decide ([`style::color`]).
fn eprint_diagnostic(diag: &Diagnostic) {
    eprint!(
        "{}",
        diag.render_styled(style::color(style::Stream::Stderr))
    );
}

/// A diagnostic prints as JSON on stdout under `--format json`; anything else
/// is a report on stderr.
fn report_problem(problem: Problem, json: bool) -> ExitCode {
    match problem {
        Problem::Diagnostics(diags) if json => print!("{}", diags.to_json_lines()),
        Problem::Diagnostics(diags) => eprint_diagnostics(&diags),
        Problem::Report(report) => style::eprint_report(&report),
    }
    ExitCode::from(EXIT_FAILURE)
}

fn reported<T>(result: Result<T, String>) -> Result<T, ExitCode> {
    result.map_err(|report| {
        style::eprint_report(&report);
        ExitCode::from(EXIT_FAILURE)
    })
}

fn read_source(path: &Path) -> Result<String, ExitCode> {
    std::fs::read_to_string(path).map_err(|err| {
        style::eprint_report(&unreadable(path, &err));
        ExitCode::from(EXIT_FAILURE)
    })
}

fn read_stdin() -> Result<String, ExitCode> {
    let mut source = String::new();
    std::io::stdin()
        .read_to_string(&mut source)
        .map_err(|err| {
            style::eprint_report(&unreadable(Path::new(STDIN_NAME), &err));
            ExitCode::from(EXIT_FAILURE)
        })?;
    Ok(source)
}

/// Why `path` could not be read as a script, with the fix for each cause.
fn unreadable(path: &Path, err: &std::io::Error) -> String {
    let shown = path.display();
    if path.is_dir() {
        let fix = if path.join(MANIFEST_NAME).is_file() {
            format!("it holds a project: cd {shown}, then run the command without a path")
        } else {
            format!(
                "name a script inside it, like {}",
                path.join("main.doge").display()
            )
        };
        return format!(
            "very folder. much confuse.\n\n  {shown} is a directory, not a script\n\nsuch fix: {fix}"
        );
    }
    match err.kind() {
        std::io::ErrorKind::NotFound => format!(
            "{MISSING_FILE_HEADLINE}\n\n  doge cannot find {shown}\n\n\
             such fix: check the path, which is relative to the current directory"
        ),
        std::io::ErrorKind::PermissionDenied => format!(
            "very file. much locked.\n\n  doge may not read {shown}: permission denied\n\n\
             such fix: give yourself read permission, like chmod u+r {shown}"
        ),
        std::io::ErrorKind::InvalidData => format!(
            "very bytes. much garbled.\n\n  {shown} is not UTF-8 text\n\n\
             such fix: save it with UTF-8 encoding"
        ),
        _ => format!(
            "very file. much unreadable.\n\n  doge cannot read {shown}: {}",
            doge_runtime::os_problem(err)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_a_handler() {
        for command in commands::COMMANDS {
            assert!(
                handler(command.name).is_some(),
                "doge {} has no handler",
                command.name
            );
        }
        assert!(handler("frobnicate").is_none());
    }
}
