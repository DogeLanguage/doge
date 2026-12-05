//! One REPL session: running entries and `:` commands against an interpreter,
//! and reporting what goes wrong the way a build or a script run would.

use std::path::Path;

use doge_compiler::{self as dc, codes, DependencyMap, Diagnostics, ReplParse, Script, Stmt};
use doge_interp::{Interp, Snippet};
use doge_runtime::{SourceMap, Value};

const HELP: &str = "\
such commands:
  :help          show this
  :load <file>   run a script in this session, with the modules it imports
  :reload        import the session's own modules again, fresh from disk
  :reset         forget everything and start a fresh session
  :quit          leave (so do wow and ctrl-d)

a bare expression shows its value. an if, for, while or pls block runs at a
blank line or at the next line that starts at the left edge. ctrl-c stops a
running snippet, or clears the line.";

const LEAVE_HINT: &str = "such leave: type :quit or wow, or press ctrl-d";
const HELP_HINT: &str = "such help: type :help";
const INTERRUPT_HEADLINE: &str = "very interrupt. much stop.";
const COMMAND_HEADLINE: &str = "very command. much confuse.";
/// Every `:` command, for the suggestion after a mistyped one.
const COMMANDS: [&str; 5] = [":help", ":load", ":reload", ":reset", ":quit"];

/// What the loop does after a step.
#[derive(PartialEq, Eq)]
pub(super) enum After {
    Continue,
    Quit,
    /// `env.exit` asked to end the session with this code.
    Exit(u8),
}

pub(super) struct Session {
    interp: Interp,
    /// Entries numbered so far; each snippet is the file `<repl-N>`.
    entries: usize,
    /// Whether anything reported an error, for the exit status of piped input.
    failed: bool,
}

impl Session {
    pub(super) fn new() -> Session {
        Session {
            interp: Interp::new(),
            entries: 0,
            failed: false,
        }
    }

    pub(super) fn failed(&self) -> bool {
        self.failed
    }

    pub(super) fn interp(&self) -> &Interp {
        &self.interp
    }

    /// Parse, check, and run one entry; echo its value or report its error.
    pub(super) fn run(&mut self, source: &str) {
        if let Some(hint) = self.word_hint(source.trim()) {
            println!("{hint}");
            return;
        }
        self.entries += 1;
        let path = format!("<repl-{}>", self.entries);
        match dc::parse_repl(&path, source) {
            ReplParse::Complete(script) => {
                self.execute(&path, source, script, Path::new(""), None, true);
            }
            ReplParse::Incomplete(diag) => self.diagnostics(&diag.into()),
            ReplParse::Error(diags) => self.diagnostics(&diags),
        }
    }

    /// `exit`, `quit`, or `help` typed alone (or called, `exit()`), when the
    /// session gave the word no meaning of its own: the line that says what to
    /// type instead.
    fn word_hint(&self, entry: &str) -> Option<&'static str> {
        let word = entry.strip_suffix("()").unwrap_or(entry);
        let hint = match word {
            "exit" | "quit" => LEAVE_HINT,
            "help" => HELP_HINT,
            _ => return None,
        };
        let bound = self
            .interp
            .session_scope()
            .globals
            .iter()
            .any(|name| name == word);
        (!bound).then_some(hint)
    }

    pub(super) fn command(&mut self, line: &str) -> After {
        let (name, argument) = match line.split_once(char::is_whitespace) {
            Some((name, rest)) => (name, rest.trim()),
            None => (line, ""),
        };
        match (name, argument) {
            (":help", "") => println!("{HELP}"),
            (":quit", "") => return After::Quit,
            (":reset", "") => self.interp = Interp::new(),
            (":reload", "") => self.reload(),
            (":load", "") => self.command_error(
                ":load needs the script to run",
                "name the file, like :load hello.doge",
            ),
            (":load", path) => self.load(path),
            (":help" | ":quit" | ":reset" | ":reload", _) => self.command_error(
                &format!("{name} takes nothing after it"),
                &format!("type {name} on its own"),
            ),
            _ => self.command_error(
                &format!("the repl has no command {name}"),
                &command_fix(name),
            ),
        }
        After::Continue
    }

    fn command_error(&mut self, detail: &str, fix: &str) {
        self.failed = true;
        crate::style::eprint_report(&format!(
            "{COMMAND_HEADLINE}\n\n  {detail}\n\nsuch fix: {fix}"
        ));
    }

    /// `:load`: the script runs into the session as one snippet; its imports
    /// resolve from its own directory and project, as `doge bark` resolves them.
    fn load(&mut self, path: &str) {
        let Ok(source) = crate::read_source(Path::new(path)) else {
            self.failed = true;
            return;
        };
        let script = match dc::parse(path, &source) {
            Ok(script) => script,
            Err(diags) => return self.diagnostics(&diags),
        };
        let deps = match crate::deps::locate(Some(path)) {
            Ok(located) => located.deps,
            Err(problem) => return self.problem(problem),
        };
        let dir = Path::new(path).parent().unwrap_or(Path::new(""));
        self.execute(path, &source, script, dir, Some(deps), false);
    }

    /// `:reload`: every user module the session imported loads again, under the
    /// names it was imported as.
    fn reload(&mut self) {
        let imports = self.interp.user_imports();
        if imports.is_empty() {
            return;
        }
        let script = Script {
            stmts: imports
                .into_iter()
                .map(|(name, file)| Stmt::Import {
                    module: name,
                    path: Some(file.to_string_lossy().into_owned()),
                    alias: None,
                    span: dc::Span::default(),
                })
                .collect(),
        };
        let path = "<reload>";
        let Some(modules) = self.modules(path, "", &script, Path::new(""), None) else {
            return;
        };
        let snippet = Snippet {
            path: path.to_string(),
            source: String::new(),
            script,
            modules,
        };
        let outcome = self.interp.reload(snippet);
        self.finish(outcome.map(|()| None), false);
    }

    /// Load and check `script`'s modules, check it against the session, and run
    /// it. `deps` is the project's dependency map when already known.
    fn execute(
        &mut self,
        path: &str,
        source: &str,
        script: Script,
        dir: &Path,
        deps: Option<DependencyMap>,
        echo: bool,
    ) {
        let Some(modules) = self.modules(path, source, &script, dir, deps) else {
            return;
        };
        let scope = self.interp.snippet_scope(&modules);
        let diags = dc::check_snippet(path, source, &script, &scope);
        self.diagnostics(&diags);
        if diags.has_errors() {
            return;
        }
        doge_interp::take_interrupt();
        let outcome = self.interp.eval_snippet(Snippet {
            path: path.to_string(),
            source: source.to_string(),
            script,
            modules,
        });
        self.finish(outcome, echo);
    }

    /// The user modules `script` imports, loaded and checked. The project's
    /// dependencies are looked up only when a `so` line could name one.
    fn modules(
        &mut self,
        path: &str,
        source: &str,
        script: &Script,
        dir: &Path,
        deps: Option<DependencyMap>,
    ) -> Option<dc::Program> {
        let deps = match deps {
            Some(deps) => deps,
            None if imports_user_modules(script) => {
                match crate::deps::locate(Some(&dir.join(path))) {
                    Ok(located) => located.deps,
                    Err(problem) => {
                        self.problem(problem);
                        return None;
                    }
                }
            }
            None => DependencyMap::new(),
        };
        let program = match dc::load_snippet_modules(dir, path, source, script, deps) {
            Ok(program) => program,
            Err(diags) => {
                self.diagnostics(&diags);
                return None;
            }
        };
        let diags = without_snippet_unused_imports(dc::check_program(&program), path);
        self.diagnostics(&diags);
        (!diags.has_errors()).then_some(program)
    }

    fn finish(&mut self, outcome: doge_runtime::DogeResult<Option<Value>>, echo: bool) {
        let _ = doge_runtime::flush_stdout();
        let interrupted = doge_interp::take_interrupt();
        match outcome {
            Err(_) if doge_runtime::exiting() => {}
            Ok(Some(Value::None)) | Ok(None) => {}
            Ok(Some(value)) => {
                if echo {
                    match doge_runtime::echo(&value, &mut self.interp) {
                        Ok(text) => println!("{text}"),
                        Err(err) => {
                            self.failed = true;
                            crate::style::eprint_uncaught(&err, self.interp.sources());
                        }
                    }
                }
            }
            Err(err) if interrupted => {
                self.failed = true;
                crate::style::eprint_report(&format!(
                    "{INTERRUPT_HEADLINE}\n\n  ctrl-c stopped the snippet{}",
                    self.stop_site(&err)
                ));
            }
            Err(err) => {
                self.failed = true;
                crate::style::eprint_uncaught(&err, self.interp.sources());
            }
        }
    }

    /// ` at path:line:column` of the code an interrupt stopped.
    fn stop_site(&self, err: &doge_runtime::DogeError) -> String {
        err.trace().first().map_or_else(String::new, |frame| {
            let path = self.interp.sources().path(frame.file);
            format!(" at {path}:{}:{}", frame.line, frame.col)
        })
    }

    /// Print every error and warning; only an error fails the session.
    fn diagnostics(&mut self, diags: &Diagnostics) {
        if diags.has_errors() {
            self.failed = true;
        }
        crate::eprint_diagnostics(diags);
    }

    fn problem(&mut self, problem: crate::deps::Problem) {
        self.failed = true;
        crate::report_problem(problem, false);
    }
}

/// The checked program of a snippet's modules has the snippet's `so` lines as
/// its entry and nothing that uses them, so its unused-import warnings there
/// are noise; the modules' own still show.
fn without_snippet_unused_imports(diags: Diagnostics, path: &str) -> Diagnostics {
    diags
        .into_vec()
        .into_iter()
        .filter(|diag| !(diag.code == codes::UNUSED_IMPORT && diag.path == path))
        .collect::<Vec<_>>()
        .into()
}

/// Whether any `so` line could name a user module rather than the stdlib.
fn imports_user_modules(script: &Script) -> bool {
    script.stmts.iter().any(|stmt| {
        matches!(stmt, Stmt::Import { module, path, alias, .. }
            if path.is_some() || dc::stdlib_module(dc::imported_name(module, alias.as_ref())).is_none())
    })
}

/// The fix for an unknown command `name`: the command it most likely misspells
/// or abbreviates, else the pointer to `:help`.
fn command_fix(name: &str) -> String {
    let mut prefixed = COMMANDS.iter().filter(|command| command.starts_with(name));
    let abbreviated = match (prefixed.next(), prefixed.next()) {
        (Some(command), None) if name.len() > 1 => Some(*command),
        _ => None,
    };
    match dc::best_match(name, COMMANDS).or(abbreviated) {
        Some(command) => format!("did you mean {command}? type :help to see the commands"),
        None => "type :help to see the commands".to_string(),
    }
}
