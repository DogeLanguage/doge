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

pub fn run() -> ExitCode {
    if io::stdin().is_terminal() {
        interactive()
    } else {
        quiet()
    }
}

/// Runs each step; `false` once the session should end.
fn perform(session: &mut Session, step: Step) -> bool {
    match step {
        Step::Run(source) => session.run(&source),
        Step::Command(line) => return session.command(&line) == After::Continue,
        Step::Exit => return false,
    }
    true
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
                unreadable_input(&format!("doge could not read the repl's input: {err}"));
                return ExitCode::FAILURE;
            }
        }
        let text = line.strip_suffix('\n').unwrap_or(&line);
        for step in input.line(text) {
            if !perform(&mut session, step) {
                return exit_code(&session);
            }
        }
    }
    if let Some(pending) = input.finish() {
        session.run(&pending);
    }
    exit_code(&session)
}

fn unreadable_input(detail: &str) {
    crate::style::eprint_report(&format!("{READ_HEADLINE}\n\n  {detail}"));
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
            unreadable_input(&format!("doge could not start the line editor: {err}"));
            return ExitCode::FAILURE;
        }
    };
    let history = editor::history_path();
    if let Some(path) = &history {
        let _ = editor.borrow_mut().load_history(path);
    }
    // Without the handler Ctrl-C still ends the session, the terminal's default.
    let _ = ctrlc::set_handler(doge_interp::interrupt);
    doge_runtime::set_line_reader(Some(gib_reader(editor.clone())));

    println!("{BANNER}");
    let mut session = Session::new();
    let mut input = Input::default();
    let mut entry = String::new();
    loop {
        crate::style::forget_reports();
        let read = {
            let mut editor = editor.borrow_mut();
            if let Some(helper) = editor.helper_mut() {
                helper.refresh(session.interp(), input.text());
            }
            editor.readline(if input.pending() { CONTINUE } else { PROMPT })
        };
        match read {
            Ok(text) => {
                entry.push_str(&text);
                entry.push('\n');
                let mut going = true;
                for step in input.block(&text) {
                    if going {
                        going = perform(&mut session, step);
                    }
                }
                if !input.pending() {
                    remember(&editor, &mut entry);
                }
                if !going {
                    break;
                }
            }
            Err(ReadlineError::Interrupted) => {
                input.clear();
                entry.clear();
            }
            Err(ReadlineError::Eof) => {
                if let Some(pending) = input.finish() {
                    session.run(&pending);
                }
                break;
            }
            Err(err) => {
                unreadable_input(&format!("doge could not read the next line: {err}"));
                break;
            }
        }
    }
    doge_runtime::set_line_reader(None);
    if let Some(path) = &history {
        save_history(&mut editor.borrow_mut(), path);
    }
    ExitCode::SUCCESS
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

/// `gib()` in an interactive session reads through the line editor, so the
/// prompt and the typed line edit like any other. Ctrl-C there stops the
/// snippet; Ctrl-D is the end of input.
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
