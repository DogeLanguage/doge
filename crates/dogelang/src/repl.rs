//! A compound construct (a block, an object, a function) spans lines until a blank
//! line runs it.

use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use doge_compiler::{parse_repl, ReplParse};
use doge_interp::Interp;
use doge_runtime::Value;

const BANNER: &str = "much doge. very repl. leave with wow or ctrl-d.";
const PROMPT: &str = "doge> ";
const CONTINUE: &str = "...   ";
const REPL_PATH: &str = "<repl>";

pub fn run() -> ExitCode {
    println!("{BANNER}");
    let mut interp = Interp::new();
    let stdin = io::stdin();
    let mut buffer = String::new();
    let mut continuing = false;

    prompt(continuing);
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };

        if continuing {
            if line.trim().is_empty() {
                // A blank line ends the compound construct: run whatever we have.
                evaluate(&mut interp, &buffer, true);
                buffer.clear();
                continuing = false;
            } else {
                buffer.push_str(&line);
                buffer.push('\n');
            }
        } else {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                prompt(false);
                continue;
            }
            if trimmed == "wow" {
                break;
            }
            buffer.clear();
            buffer.push_str(&line);
            buffer.push('\n');
            continuing = !evaluate(&mut interp, &buffer, false);
            if !continuing {
                buffer.clear();
            }
        }
        prompt(continuing);
    }

    // A trailing newline so the shell prompt lands on its own line after ctrl-d.
    println!();
    ExitCode::SUCCESS
}

fn prompt(continuing: bool) {
    let prompt = if continuing { CONTINUE } else { PROMPT };
    print!("{prompt}");
    let _ = io::stdout().flush();
}

/// `false` when the snippet needs more input. With `force` (a blank line ended a
/// compound), an incomplete snippet is reported as an error instead.
fn evaluate(interp: &mut Interp, source: &str, force: bool) -> bool {
    match parse_repl(REPL_PATH, source) {
        ReplParse::Complete(script) => {
            run_checked(interp, source, &script);
            true
        }
        ReplParse::Incomplete(diag) => {
            if force {
                crate::eprint_diagnostic(&diag);
                true
            } else {
                false
            }
        }
        ReplParse::Error(diags) => {
            crate::eprint_diagnostics(&diags);
            true
        }
    }
}

fn run_checked(interp: &mut Interp, source: &str, script: &doge_compiler::Script) {
    let session = interp.session_scope();
    let diags = doge_compiler::check_snippet(REPL_PATH, source, script, &session);
    crate::eprint_diagnostics(&diags);
    if diags.has_errors() {
        return;
    }
    let outcome = interp.eval_snippet(REPL_PATH, script);
    let _ = doge_runtime::flush_stdout();
    match outcome {
        Ok(Some(Value::None)) | Ok(None) => {}
        Ok(Some(value)) => println!("{value}"),
        Err(err) => {
            let (_, line) = interp.error_site();
            let lines = doge_compiler::split_source_lines(source);
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            eprintln!(
                "{}",
                doge_runtime::uncaught_report(&err, REPL_PATH, &lines, line)
            );
        }
    }
}
