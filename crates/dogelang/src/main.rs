mod build;
mod cache;
mod deps;
mod fnv;
mod new;
mod repl;
mod rust_version;
#[cfg(test)]
mod script_lock;
mod test;

use std::path::Path;
use std::process::ExitCode;

use deps::Located;
use doge_compiler::DependencyMap;

const EXIT_OK: u8 = 0;
const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;

const USAGE: &str = "such usage: doge <new|bark|build|check|fmt|test|lsp|repl> [name|script.doge]";
const LSP_ERROR_HEADLINE: &str = "very server. much broken.";
const MISSING_FILE_HEADLINE: &str = "very missing. much file.";
const UNFORMATTED_HEADLINE: &str = "very messy. much unformatted.";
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
    match args.as_slice() {
        [cmd, name] if cmd == "new" => new::run(name),
        [cmd, path, rest @ ..] if cmd == "bark" => run_bark(Some(path), rest),
        [cmd] if cmd == "bark" => run_bark(None, &[]),
        [cmd, path] if cmd == "build" => run_build(Some(path)),
        [cmd] if cmd == "build" => run_build(None),
        [cmd, path] if cmd == "check" => run_check(Some(path)),
        [cmd] if cmd == "check" => run_check(None),
        [cmd, path] if cmd == "fmt" => run_fmt(path, false),
        [cmd, flag, path] if cmd == "fmt" && flag == "--check" => run_fmt(path, true),
        [cmd, path] if cmd == "test" => {
            let path = path.to_string();
            on_big_stack(move || test::run_test(&path)).unwrap_or_else(|code| code)
        }
        [cmd] if cmd == "lsp" => run_lsp(),
        // LSP clients append `--stdio` when they spawn a server over stdio; the VS
        // Code extension's client always does.
        [cmd, flag] if cmd == "lsp" && flag == "--stdio" => run_lsp(),
        [cmd] if cmd == "repl" => on_big_stack(repl::run).unwrap_or_else(|code| code),
        [] => on_big_stack(repl::run).unwrap_or_else(|code| code),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(EXIT_USAGE)
        }
    }
}

fn run_bark(path: Option<&str>, args: &[String]) -> ExitCode {
    let located = match deps::locate(path) {
        Ok(located) => located,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(EXIT_FAILURE);
        }
    };
    if std::env::var_os(INTERP_ENV).is_some() {
        let args = args.to_vec();
        return on_big_stack(move || run_interpreted(located, args)).unwrap_or_else(|code| code);
    }
    let generated = match compile_program(&located.entry, located.deps) {
        Ok(generated) => generated,
        Err(code) => return code,
    };
    let binary = match build::ensure_binary(&generated) {
        Ok(binary) => binary,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(EXIT_FAILURE);
        }
    };
    match build::spawn(&binary, args) {
        Ok(code) => ExitCode::from(code as u8),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(EXIT_FAILURE)
        }
    }
}

fn run_build(path: Option<&str>) -> ExitCode {
    let located = match deps::locate(path) {
        Ok(located) => located,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(EXIT_FAILURE);
        }
    };
    let stem = binary_stem(&located);
    let generated = match compile_program(&located.entry, located.deps) {
        Ok(generated) => generated,
        Err(code) => return code,
    };
    let binary = match build::ensure_binary(&generated) {
        Ok(binary) => binary,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(EXIT_FAILURE);
        }
    };
    match build::copy_to_cwd(&binary, &stem) {
        Ok(()) => {
            println!("such binary: ./{stem}");
            ExitCode::from(EXIT_OK)
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(EXIT_FAILURE)
        }
    }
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

fn run_check(path: Option<&str>) -> ExitCode {
    let located = match deps::locate(path) {
        Ok(located) => located,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(EXIT_FAILURE);
        }
    };
    let entry = located.entry.to_string_lossy().into_owned();
    let source = match read_source(&entry) {
        Ok(source) => source,
        Err(code) => return code,
    };

    let program = match doge_compiler::load_program_with_deps(&entry, &source, located.deps) {
        Ok(program) => program,
        Err(diag) => {
            eprint!("{}", diag.render());
            return ExitCode::from(EXIT_FAILURE);
        }
    };

    if let Err(diag) = doge_compiler::check_program(&program) {
        eprint!("{}", diag.render());
        return ExitCode::from(EXIT_FAILURE);
    }

    print!("{}", doge_compiler::dump(&program.files[0].script));
    ExitCode::from(EXIT_OK)
}

fn run_fmt(path: &str, check: bool) -> ExitCode {
    let source = match read_source(path) {
        Ok(source) => source,
        Err(code) => return code,
    };
    let formatted = match doge_compiler::format(path, &source) {
        Ok(formatted) => formatted,
        Err(diag) => {
            eprint!("{}", diag.render());
            return ExitCode::from(EXIT_FAILURE);
        }
    };

    if check {
        if formatted == source {
            return ExitCode::from(EXIT_OK);
        }
        eprintln!("{UNFORMATTED_HEADLINE}\n\n  {path} needs formatting: run doge fmt {path}");
        return ExitCode::from(EXIT_FAILURE);
    }

    if formatted == source {
        return ExitCode::from(EXIT_OK);
    }
    match std::fs::write(path, &formatted) {
        Ok(()) => {
            println!("such format: {path}");
            ExitCode::from(EXIT_OK)
        }
        Err(err) => {
            eprintln!("very disk. much sad.\n\n  doge could not write {path}: {err}");
            ExitCode::from(EXIT_FAILURE)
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
    let entry = located.entry.to_string_lossy().into_owned();
    let source = match read_source(&entry) {
        Ok(source) => source,
        Err(code) => return code,
    };
    let program = match doge_compiler::load_program_with_deps(&entry, &source, located.deps) {
        Ok(program) => program,
        Err(diag) => {
            eprint!("{}", diag.render());
            return ExitCode::from(EXIT_FAILURE);
        }
    };
    if let Err(diag) = doge_compiler::check_program(&program) {
        eprint!("{}", diag.render());
        return ExitCode::from(EXIT_FAILURE);
    }
    let program = std::sync::Arc::new(program);
    let mut interp = doge_interp::Interp::new();
    let result = interp.run(program.clone());
    let (fid, line) = interp.error_site();
    let file = &program.files[fid];
    let lines = doge_compiler::split_source_lines(&file.source);
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    doge_runtime::finish_run(result, &file.path, &lines, line)
}

/// Prints any diagnostic itself; the `Err` is the exit code.
fn compile_program(entry: &Path, deps: DependencyMap) -> Result<String, ExitCode> {
    let entry = entry.to_string_lossy().into_owned();
    let source = read_source(&entry)?;
    let program = match doge_compiler::load_program_with_deps(&entry, &source, deps) {
        Ok(program) => program,
        Err(diag) => {
            eprint!("{}", diag.render());
            return Err(ExitCode::from(EXIT_FAILURE));
        }
    };
    if let Err(diag) = doge_compiler::check_program(&program) {
        eprint!("{}", diag.render());
        return Err(ExitCode::from(EXIT_FAILURE));
    }
    Ok(doge_compiler::generate_program(&program))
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
