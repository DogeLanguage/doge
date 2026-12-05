//! The interactive line editor: editing, history kept across sessions, and tab
//! completion from the compiler's own completion plus what the session defined.

use std::borrow::Cow;
use std::path::PathBuf;

use doge_compiler::{self as dc, Stmt};
use doge_interp::Interp;
use rustyline::completion::{Completer, FilenameCompleter, Pair};
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::history::FileHistory;
use rustyline::validate::Validator;
use rustyline::{Config, Context, Editor, Helper};

use crate::cache::{first_dir, Platform, PLATFORM};

/// Entries kept in the history file.
const HISTORY_SIZE: usize = 1000;
const HISTORY_FILE: &str = "repl_history";
/// Names the history file; set but empty, history is not kept.
const HISTORY_ENV: &str = "DOGE_HISTORY";
const INDENT: &str = "    ";
const COMMANDS: &[&str] = &[":help", ":load ", ":reload", ":reset", ":quit"];
const LOAD_COMMAND: &str = ":load ";

pub(super) type LineEditor = Editor<DogeHelper, FileHistory>;

pub(super) fn new_editor() -> rustyline::Result<LineEditor> {
    let config = Config::builder()
        .max_history_size(HISTORY_SIZE)?
        .history_ignore_dups(true)?
        .auto_add_history(false)
        .build();
    let mut editor = LineEditor::with_config(config)?;
    editor.set_helper(Some(DogeHelper::default()));
    Ok(editor)
}

/// The history file: `DOGE_HISTORY`, else the platform's state directory:
/// `$XDG_STATE_HOME/doge` (else `~/.local/state/doge`) on Linux and other Unix,
/// `~/Library/Application Support/doge` on macOS, `%LOCALAPPDATA%\doge` on Windows.
pub(super) fn history_path() -> Option<PathBuf> {
    match std::env::var_os(HISTORY_ENV) {
        Some(path) if path.is_empty() => None,
        Some(path) => Some(PathBuf::from(path)),
        None => history_path_from(PLATFORM, crate::cache::env_value),
    }
}

fn history_path_from<F>(platform: Platform, lookup: F) -> Option<PathBuf>
where
    F: Fn(&str) -> Option<String>,
{
    let candidates: &[(&str, &[&str])] = match platform {
        Platform::MacOs => &[("HOME", &["Library", "Application Support", "doge"])],
        Platform::Windows => &[
            ("LOCALAPPDATA", &["doge"]),
            ("HOME", &[".local", "state", "doge"]),
        ],
        Platform::OtherUnix => &[
            ("XDG_STATE_HOME", &["doge"]),
            ("HOME", &[".local", "state", "doge"]),
        ],
    };
    first_dir(candidates, lookup).map(|dir| dir.join(HISTORY_FILE))
}

/// What completion knows beyond the text being typed.
#[derive(Default)]
pub(super) struct DogeHelper {
    /// Lines of an entry still being typed, before the current one.
    pending: String,
    /// `so` lines for the session's stdlib imports, so module members complete.
    preamble: String,
    /// Every name the session defined.
    names: Vec<String>,
    /// Each user module the session imported, with its members.
    modules: Vec<(String, Vec<String>)>,
    files: FilenameCompleter,
}

impl DogeHelper {
    pub(super) fn refresh(&mut self, interp: &Interp, pending: &str) {
        let scope = interp.session_scope();
        self.pending = pending.to_string();
        self.preamble = scope
            .modules
            .iter()
            .map(|(name, module)| {
                if module.name == name {
                    format!("so {name}\n")
                } else {
                    format!("so {} aka {name}\n", module.name)
                }
            })
            .collect();
        self.names = scope.globals;
        self.modules = scope
            .user_modules
            .iter()
            .map(|module| (module.name.clone(), members(&module.stmts)))
            .collect();
    }

    fn candidates(&self, before: &str, word: &str) -> Vec<String> {
        let source = format!("{}{}{before}", self.preamble, self.pending);
        let line = source.matches('\n').count() as u32 + 1;
        let col = source
            .rsplit('\n')
            .next()
            .map_or(0, |last| last.chars().count()) as u32
            + 1;
        let mut labels: Vec<String> = dc::complete("<repl>", &source, line, col)
            .into_iter()
            .map(|completion| completion.label)
            .collect();
        let head = &before[..before.len() - word.len()];
        match head.strip_suffix('.') {
            Some(base) => {
                let base = &base[base
                    .rfind(|c: char| !is_name_char(c))
                    .map_or(0, |at| at + 1)..];
                if let Some((_, members)) = self.modules.iter().find(|(name, _)| name == base) {
                    labels.extend(members.iter().cloned());
                }
            }
            None => {
                labels.extend(self.names.iter().cloned());
                labels.extend(self.modules.iter().map(|(name, _)| name.clone()));
            }
        }
        labels.retain(|label| label.starts_with(word));
        labels.sort();
        labels.dedup();
        labels
    }
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A module's public names: its functions, objects, and constants.
fn members(stmts: &[Stmt]) -> Vec<String> {
    stmts
        .iter()
        .filter_map(|stmt| match stmt {
            Stmt::FuncDef { name, .. }
            | Stmt::ObjDef { name, .. }
            | Stmt::ConstDecl { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

fn pairs(labels: Vec<String>) -> Vec<Pair> {
    labels
        .into_iter()
        .map(|label| Pair {
            display: label.clone(),
            replacement: label,
        })
        .collect()
}

impl Completer for DogeHelper {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        let before = &line[..pos];
        let current = before.rsplit('\n').next().unwrap_or(before);
        if current.trim().is_empty() {
            return Ok((pos, pairs(vec![INDENT.to_string()])));
        }
        if self.pending.is_empty() && !before.contains('\n') && before.starts_with(':') {
            if before.starts_with(LOAD_COMMAND) {
                return self.files.complete_path(line, pos);
            }
            let commands = COMMANDS
                .iter()
                .filter(|command| command.starts_with(before))
                .map(|command| command.to_string())
                .collect();
            return Ok((0, pairs(commands)));
        }
        let start = before.rfind(|c: char| !is_name_char(c)).map_or(0, |at| {
            at + before[at..].chars().next().map_or(1, char::len_utf8)
        });
        let word = &before[start..];
        Ok((start, pairs(self.candidates(before, word))))
    }
}

impl Hinter for DogeHelper {
    type Hint = String;
}

impl Highlighter for DogeHelper {
    fn highlight<'l>(&self, line: &'l str, _pos: usize) -> Cow<'l, str> {
        Cow::Borrowed(line)
    }
}

impl Validator for DogeHelper {}

impl Helper for DogeHelper {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    const VARS: &[(&str, &str)] = &[
        ("XDG_STATE_HOME", "/xdg"),
        ("HOME", "/home/user"),
        ("LOCALAPPDATA", "/local"),
    ];

    #[cfg(unix)]
    fn path_with(platform: Platform, vars: &[(&str, &str)]) -> Option<PathBuf> {
        history_path_from(platform, |var| {
            vars.iter()
                .find(|(name, _)| *name == var)
                .map(|(_, value)| value.to_string())
        })
    }

    #[cfg(unix)]
    #[test]
    fn history_lives_in_each_platforms_state_directory() {
        let at = |path: &str| Some(PathBuf::from(path));
        assert_eq!(
            path_with(Platform::OtherUnix, VARS),
            at("/xdg/doge/repl_history")
        );
        assert_eq!(
            path_with(Platform::OtherUnix, &VARS[1..]),
            at("/home/user/.local/state/doge/repl_history")
        );
        assert_eq!(
            path_with(
                Platform::OtherUnix,
                &[("XDG_STATE_HOME", "relative"), VARS[1]]
            ),
            at("/home/user/.local/state/doge/repl_history")
        );
        assert_eq!(
            path_with(Platform::MacOs, VARS),
            at("/home/user/Library/Application Support/doge/repl_history")
        );
        assert_eq!(
            path_with(Platform::Windows, VARS),
            at("/local/doge/repl_history")
        );
        assert_eq!(path_with(Platform::OtherUnix, &[]), None);
    }

    fn helper_after(snippets: &[&str], pending: &str) -> DogeHelper {
        let mut interp = Interp::new();
        for source in snippets {
            let dc::ReplParse::Complete(script) = dc::parse_repl("<repl>", source) else {
                panic!("{source:?} does not parse");
            };
            let modules = dc::load_snippet_modules(
                std::path::Path::new("."),
                "<repl>",
                source,
                &script,
                dc::DependencyMap::new(),
            )
            .expect("loads");
            interp
                .eval_snippet(doge_interp::Snippet {
                    path: "<repl>".to_string(),
                    source: source.to_string(),
                    script,
                    modules,
                })
                .expect("runs");
        }
        let mut helper = DogeHelper::default();
        helper.refresh(&interp, pending);
        helper
    }

    #[test]
    fn completion_offers_session_names_keywords_and_stdlib_members() {
        let helper = helper_after(&["so nerd\nsuch kabosu = 1\n"], "");
        assert_eq!(helper.candidates("bark kab", "kab"), ["kabosu"]);
        assert!(helper.candidates("wh", "wh").contains(&"while".to_string()));
        assert!(helper
            .candidates("nerd.sq", "sq")
            .contains(&"sqrt".to_string()));
    }

    #[test]
    fn completion_sees_the_lines_already_typed() {
        let helper = helper_after(&[], "such f much shibe:\n");
        assert_eq!(helper.candidates("    return shi", "shi"), ["shibe"]);
    }
}
