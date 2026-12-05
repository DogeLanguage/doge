//! Explaining a name doge does not know: another language's spelling of a doge
//! word (`null`, `print(x)`, `break`), a name declared after its use or inside
//! another function, a stdlib module used without its import, or a near miss of a
//! name in scope ("did you mean").

use super::*;
use crate::diagnostics::best_match;
use crate::resolve::{Block, Declaration, FileNames, Unknown};

/// Words from other languages that are unknown names in doge, with the doge
/// spelling and how to say it. A replacement in `Some` is a drop-in fix.
const FOREIGN_NAMES: &[(&str, Option<&str>, &str)] = &[
    ("null", Some("none"), "doge writes nothing as none"),
    ("nil", Some("none"), "doge writes nothing as none"),
    ("NULL", Some("none"), "doge writes nothing as none"),
    ("undefined", Some("none"), "doge writes nothing as none"),
    (
        "this",
        Some("self"),
        "a method reaches its object through self",
    ),
    ("print", None, "doge prints with bark: bark value"),
    ("println", None, "doge prints with bark: bark value"),
    ("break", None, "doge leaves a loop with bork"),
    (
        "raise",
        None,
        "doge raises an error with bonk: bonk \"what went wrong\"",
    ),
    (
        "throw",
        None,
        "doge raises an error with bonk: bonk \"what went wrong\"",
    ),
    ("require", None, "doge imports a module with so: so name"),
];

/// Where the top level first binds `name` as a variable.
pub(super) fn first_variable(names: &FileNames, name: &str) -> Option<Span> {
    names
        .declarations
        .iter()
        .find(|d| d.name == name && d.owner.is_none() && d.variable)
        .map(|d| d.span)
}

impl Checker<'_> {
    pub(super) fn unknown_name(&self, name: &str, span: Span, unknown: &Unknown) -> Diagnostic {
        let diag = self.diag(
            codes::UNKNOWN_NAME,
            span,
            format!("doge does not know the name {name}"),
        );
        self.explain_unknown(diag, name, span, unknown)
    }

    /// Add the likeliest reason `name`, used at `span`, is unknown: another
    /// language's word, a declaration later on or in another function, or a
    /// close name in scope. Otherwise, the hint to declare it.
    pub(super) fn explain_unknown(
        &self,
        diag: Diagnostic,
        name: &str,
        span: Span,
        unknown: &Unknown,
    ) -> Diagnostic {
        if let Some((_, doge, message)) = FOREIGN_NAMES.iter().find(|(word, ..)| *word == name) {
            return match doge {
                Some(doge) if *doge != "self" || unknown.sees_self => diag.with_suggestion(
                    self.lines,
                    span,
                    *doge,
                    format!("{message}: write {doge}"),
                ),
                _ => diag.with_hint(*message),
            };
        }
        match &unknown.class_const {
            Some((class, true)) => {
                let fixed = format!("{class}.{name}");
                let hint =
                    format!("a class constant reads another through its class: write {fixed}");
                return diag.with_suggestion(self.lines, span, fixed, hint);
            }
            Some((class, false)) if name == "self" => {
                return diag.with_hint(format!(
                    "a constant of {class} is set once, where the class is defined, with no object to name: self works only inside a method"
                ));
            }
            _ if name == "self" && !unknown.sees_self => {
                return diag.with_hint(
                    "self names the object a method runs on, so it works only inside a method",
                );
            }
            _ => {}
        }
        if let Some((at, label, hint)) = self.declared_elsewhere(name, span, &unknown.owners) {
            return diag.with_label(self.lines, at, label).with_hint(hint);
        }
        if crate::stdlib::module(name).is_some() {
            return diag.with_suggestion(
                self.lines,
                Span::on_line(1, 1, 0, 0, 0),
                format!("so {name}\n"),
                format!("import it first: so {name}"),
            );
        }
        let keywords = ["true", "false", "none"];
        let in_scope = unknown
            .visible
            .iter()
            .map(String::as_str)
            .chain(crate::builtins::BUILTINS.iter().map(|b| b.name))
            .chain(BUILTIN_CLASSES)
            .chain(keywords);
        match best_match(name, in_scope) {
            Some(close) => {
                diag.with_suggestion(self.lines, span, close, format!("did you mean {close}?"))
            }
            None => diag.with_hint(format!("declare it first: such {name} = …")),
        }
    }

    /// `name` is bound somewhere this use cannot see, later in the same scope or
    /// inside another function: where, the label there, and the fix.
    fn declared_elsewhere(
        &self,
        name: &str,
        span: Span,
        owners: &[Span],
    ) -> Option<(Span, String, String)> {
        let mut found = self.names.declarations.iter().filter(|d| d.name == name);
        let visible = |d: &&Declaration| d.owner.is_none_or(|owner| owners.contains(&owner));
        if let Some(own) = found.clone().find(|d| {
            let lambda = owners.last().filter(|lambda| lambda.start > d.span.start);
            let plain = d.variable && d.scoped.is_none();
            plain && visible(d) && lambda.is_some_and(|lambda| d.owner != Some(*lambda))
        }) {
            return Some((
                own.span,
                format!("{name} is set only once this line finishes"),
                format!(
                    "a much function cannot call itself through the variable it is assigned to: define it as a function instead, such {name} much …: … wow"
                ),
            ));
        }
        if let Some(gone) = found.clone().find(|d| {
            let gone = match d.scoped {
                Some(Block::Comprehension) => d.span.start < span.start,
                scoped => scoped.is_some(),
            };
            visible(d) && gone
        }) {
            let (what, block, keep) = match gone.scoped {
                Some(Block::Handler) => (
                    "caught error's name",
                    "oh no block",
                    "such failure = none before pls",
                ),
                Some(Block::Comprehension) => {
                    return Some((
                        gone.span,
                        format!("{name} exists only inside this comprehension"),
                        "a comprehension's variables exist only in its item and the clauses after them: to keep a value, use a for loop".to_string(),
                    ))
                }
                _ => ("loop variable", "loop", "such last = none before the loop"),
            };
            return Some((
                gone.span,
                format!("{name} exists only inside this {block}"),
                format!(
                    "a {what} exists only inside its {block}: to keep its value, declare a variable first ({keep}) and assign it inside"
                ),
            ));
        }
        if let Some(later) = found
            .clone()
            .find(|d| visible(d) && d.span.start > span.start)
        {
            if later.scoped == Some(Block::Comprehension) {
                return Some((
                    later.span,
                    format!("{name} is bound by a later for clause here"),
                    "a comprehension runs its for clauses left to right, outermost first: [x for row in rows for x in row]".to_string(),
                ));
            }
            let what = if later.variable {
                "declared"
            } else {
                "defined"
            };
            return Some((
                later.span,
                format!("{name} is {what} here, on line {}", later.span.line),
                format!("move this use below line {}", later.span.line),
            ));
        }
        let other = found.find(|d| !visible(d))?;
        Some((
            other.span,
            format!("{name} belongs to another function here"),
            "a function sees only its own names and the top level: pass it in as an argument"
                .to_string(),
        ))
    }

    /// A statement written in another language that parses as a doge expression:
    /// `print(x)`, `raise(x)`, `break`, when the name is not one of the script's.
    pub(super) fn foreign_statement(&self, expr: &Expr) -> Result<(), Diagnostic> {
        let (word, at, span, doge, args) = match expr {
            Expr::Ident { name, span, .. } if name == "break" => (name, *span, *span, "bork", None),
            Expr::Call {
                callee,
                args,
                kwargs,
                span,
            } if kwargs.is_empty() && args.len() == 1 => match callee.as_ref() {
                Expr::Ident { name, span: at, .. }
                    if matches!(name.as_str(), "print" | "println") =>
                {
                    (name, *at, *span, "bark", Some(&args[0]))
                }
                Expr::Ident { name, span: at, .. }
                    if matches!(name.as_str(), "raise" | "throw") =>
                {
                    (name, *at, *span, "bonk", Some(&args[0]))
                }
                _ => return Ok(()),
            },
            _ => return Ok(()),
        };
        if self.unknown_at(at).is_none() {
            return Ok(());
        }
        let fixed = match args {
            None => Some(doge.to_string()),
            Some(arg) => self
                .source_text(arg.span())
                .map(|text| format!("{doge} {text}")),
        };
        let diag = self.diag(
            codes::FOREIGN_SYNTAX,
            span,
            format!("doge has no {word}: it spells this {doge}"),
        );
        Err(match fixed {
            Some(fixed) => {
                diag.with_suggestion(self.lines, span, fixed.clone(), format!("write {fixed}"))
            }
            None => diag.with_hint(format!("write {doge} instead")),
        })
    }

    /// The source text `span` covers, when it lies on one line.
    fn source_text(&self, span: Span) -> Option<String> {
        if span.line != span.end_line {
            return None;
        }
        let line = self.lines.get(span.line as usize - 1)?;
        let text: String = line
            .chars()
            .skip(span.col as usize - 1)
            .take((span.end_col - span.col) as usize)
            .collect();
        Some(text)
    }
}
