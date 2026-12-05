//! `doge repl`. On a terminal it is interactive: a line editor with history and
//! completion, and Ctrl-C stops a running snippet. With other input (a pipe, a
//! file) it runs that input the same way but quietly: no banner, no prompts,
//! and the exit status says whether anything failed.

mod editor;
mod input;
mod session;

use std::cell::RefCell;
use std::io::{self, IsTerminal};
use std::process::ExitCode;
use std::rc::Rc;

use rustyline::error::ReadlineError;

use editor::LineEditor;
use input::{Input, Step};
use session::{After, Session};

const BANNER: &str = "much doge. very repl. type :help for help; wow, :quit or ctrl-d to leave.";
const PROMPT: &str = "doge> ";
const CONTINUE: &str = "...   ";
const READ_HEADLINE: &str = "very input. much unreadable.";
const EDITOR_FIX: &str =
    "run doge repl in a working terminal, or pipe the lines in: doge repl < lines.doge";

pub fn run() -> ExitCode {
    doge_runtime::trap_exit(true);
    if io::stdin().is_terminal() {
        interactive()
    } else {
        quiet()
    }
}

/// Runs each step. `env.exit` ends the session with its code, even one a pup
/// called while the session waited for input: then before the step runs.
fn perform(session: &mut Session, step: Step) -> After {
    if let Some(code) = doge_runtime::take_exit() {
        return After::Exit(code);
    }
    let after = match step {
        Step::Run(source) => {
            session.run(&source);
            After::Continue
        }
        Step::Command(line) => session.command(&line),
        Step::Exit => After::Quit,
    };
    doge_runtime::take_exit().map_or(after, After::Exit)
}

fn quiet() -> ExitCode {
    let mut session = Session::new();
    let mut input = Input::default();
    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        line.clear();
        match stdin.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => {
                let cause = doge_runtime::os_problem(&err);
                let detail = format!("doge could not read the repl's input: {cause}");
                let fix = match err.kind() {
                    io::ErrorKind::InvalidData => "send the repl UTF-8 text",
                    _ => "check what feeds the repl its input, then try again",
                };
                unreadable_input(&detail, fix);
                return ExitCode::FAILURE;
            }
        }
        let text = line.strip_suffix('\n').unwrap_or(&line);
        for step in input.line(text) {
            match perform(&mut session, step) {
                After::Continue => {}
                After::Quit => return exit_code(&session),
                After::Exit(code) => return ExitCode::from(code),
            }
        }
    }
    if let Some(pending) = input.finish() {
        if let After::Exit(code) = perform(&mut session, Step::Run(pending)) {
            return ExitCode::from(code);
        }
    }
    exit_code(&session)
}

fn unreadable_input(detail: &str, fix: &str) {
    crate::style::eprint_report(&format!("{READ_HEADLINE}\n\n  {detail}\n\nsuch fix: {fix}"));
}

/// Why the line editor failed, in plain words: never the system's own error text.
fn editor_problem(err: &ReadlineError) -> String {
    match err {
        ReadlineError::Io(err) => doge_runtime::os_problem(err),
        #[cfg(unix)]
        ReadlineError::Errno(errno) => {
            doge_runtime::os_problem(&io::Error::from_raw_os_error(*errno as i32))
        }
        _ => "the terminal reported a problem".to_string(),
    }
}

fn exit_code(session: &Session) -> ExitCode {
    if session.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn interactive() -> ExitCode {
    let editor = match editor::new_editor() {
        Ok(editor) => Rc::new(RefCell::new(editor)),
        Err(err) => {
            let cause = editor_problem(&err);
            let detail = format!("doge could not start the line editor: {cause}");
            unreadable_input(&detail, EDITOR_FIX);
            return ExitCode::FAILURE;
        }
    };
    let history = editor::history_path();
    if let Some(path) = &history {
        let _ = editor.borrow_mut().load_history(path);
    }
    // Without the handler Ctrl-C still ends the session, the terminal's default.
    if ctrlc::set_handler(doge_interp::interrupt).is_ok() {
        doge_runtime::catch_interrupts();
    }
    doge_runtime::set_line_reader(Some(gib_reader(editor.clone())));

    println!("{BANNER}");
    let mut session = Session::new();
    let mut input = Input::default();
    let mut entry = String::new();
    let mut ending = After::Continue;
    loop {
        crate::style::forget_reports();
        if let Some(code) = doge_runtime::take_exit() {
            ending = After::Exit(code);
            break;
        }
        let prompt = if input.pending() { CONTINUE } else { PROMPT };
        let read = if doge_runtime::input_left() {
            left_entry(prompt)
        } else {
            let mut editor = editor.borrow_mut();
            if let Some(helper) = editor.helper_mut() {
                helper.refresh(session.interp(), input.text());
            }
            editor.readline(prompt)
        };
        match read {
            Ok(text) => {
                entry.push_str(&text);
                entry.push('\n');
                let steps = input.block(&text);
                let finished = !steps.is_empty();
                for step in steps {
                    if ending == After::Continue {
                        ending = perform(&mut session, step);
                    }
                }
                if !input.pending() {
                    remember(&editor, &mut entry);
                } else if finished {
                    let started = input.text().to_string();
                    if let Some(done) = entry.strip_suffix(&started) {
                        remember(&editor, &mut done.to_string());
                        entry = started;
                    }
                }
                if ending != After::Continue {
                    break;
                }
            }
            Err(ReadlineError::Interrupted) => {
                input.clear();
                entry.clear();
            }
            Err(ReadlineError::Eof) => {
                if let Some(pending) = input.finish() {
                    ending = perform(&mut session, Step::Run(pending));
                }
                break;
            }
            Err(err) => {
                let detail = format!(
                    "doge could not read the next line: {}",
                    editor_problem(&err)
                );
                unreadable_input(&detail, EDITOR_FIX);
                break;
            }
        }
    }
    doge_runtime::set_line_reader(None);
    if let Some(path) = &history {
        save_history(&mut editor.borrow_mut(), path);
    }
    match ending {
        After::Exit(code) => ExitCode::from(code),
        After::Continue | After::Quit => ExitCode::SUCCESS,
    }
}

/// A finished entry joins the history whole, so recalling it brings back every
/// line of a construct at once.
fn remember(editor: &Rc<RefCell<LineEditor>>, entry: &mut String) {
    let text = entry.trim_end();
    if !text.trim().is_empty() {
        let _ = editor.borrow_mut().add_history_entry(text);
    }
    entry.clear();
}

/// History that cannot be written is skipped quietly: the session itself
/// worked, and a warning on every exit would only nag.
fn save_history(editor: &mut LineEditor, path: &std::path::Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = editor.append_history(path);
}

/// An entry read through the input a pup's stopped `gib` left behind, without
/// line editing: the line editor would compete with that read for the
/// terminal. Outcomes are the line editor's; a pup's `env.exit` reads as an
/// interrupt, and the loop then ends the session.
fn left_entry(prompt: &str) -> rustyline::Result<String> {
    match doge_runtime::read_left_line(prompt) {
        Ok(Ok(Some(line))) => Ok(line.trim_end_matches(['\n', '\r']).to_string()),
        Ok(Ok(None)) => Err(ReadlineError::Eof),
        Ok(Err(err)) => Err(ReadlineError::Io(err)),
        Err(_) if doge_interp::take_interrupt() => {
            println!();
            Err(ReadlineError::Interrupted)
        }
        Err(_) if doge_runtime::exiting() => Err(ReadlineError::Interrupted),
        Err(err) => Err(ReadlineError::Io(io::Error::other(err.message))),
    }
}

/// `gib()` and `env.slurp()` in an interactive session read through the line
/// editor, so the prompt and the typed lines edit like any other. Ctrl-C there
/// stops the snippet; Ctrl-D is the end of input.
fn gib_reader(editor: Rc<RefCell<LineEditor>>) -> doge_runtime::LineReader {
    Box::new(move |prompt| match editor.borrow_mut().readline(prompt) {
        Ok(line) => Ok(Some(line)),
        Err(ReadlineError::Eof) => Ok(None),
        Err(ReadlineError::Interrupted) => {
            doge_interp::interrupt();
            Err(io::Error::from(io::ErrorKind::Interrupted))
        }
        Err(ReadlineError::Io(err)) => Err(err),
        Err(err) => Err(io::Error::other(err.to_string())),
    })
}
