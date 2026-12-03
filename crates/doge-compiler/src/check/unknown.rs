//! Explaining a name doge does not know: another language's spelling of a doge
//! word (`null`, `print(x)`, `break`), a name declared after its use or inside
//! another function, or a near miss of a name in scope ("did you mean").

use super::*;
use crate::diagnostics::best_match;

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

/// Where each name in a file is bound: its spans, each with the function it
/// belongs to (`None` for the top level) and whether it is a variable.
#[derive(Default)]
pub(super) struct Declarations(HashMap<String, Vec<Declaration>>);

struct Declaration {
    span: Span,
    owner: Option<Span>,
    variable: bool,
}

impl Declarations {
    /// Where the top level first binds `name` as a variable.
    pub(super) fn first_variable(&self, name: &str) -> Option<Span> {
        self.0
            .get(name)?
            .iter()
            .find(|d| d.owner.is_none() && d.variable)
            .map(|d| d.span)
    }

    fn add(&mut self, name: &str, span: Span, owner: Option<Span>, variable: bool) {
        self.0
            .entry(name.to_string())
            .or_default()
            .push(Declaration {
                span,
                owner,
                variable,
            });
    }

    fn collect(&mut self, stmts: &[Stmt], owner: Option<Span>) {
        for stmt in stmts {
            for (name, span) in super::scopes::stmt_bindings(stmt) {
                self.add(name, span, owner, true);
            }
            match stmt {
                Stmt::FuncDef {
                    name,
                    params,
                    body,
                    span,
                } => {
                    self.add(name, *span, owner, false);
                    self.function(params, body, *span);
                }
                Stmt::ObjDef {
                    name,
                    methods,
                    span,
                    ..
                } => {
                    self.add(name, *span, owner, false);
                    for method in methods {
                        if let Stmt::FuncDef {
                            params, body, span, ..
                        } = method
                        {
                            self.function(params, body, *span);
                        }
                    }
                }
                Stmt::Import { module, span, .. } => self.add(module, *span, owner, false),
                _ => for_each_child_block(stmt, &mut |block| self.collect(block, owner)),
            }
        }
    }

    fn function(&mut self, params: &Params, body: &[Stmt], span: Span) {
        for param in &params.params {
            self.add(&param.name, param.span, Some(span), true);
        }
        self.collect(body, Some(span));
    }
}

/// Every binding in `script`, for [`Checker::explain_unknown`].
pub(super) fn declarations(script: &Script) -> Declarations {
    let mut found = Declarations::default();
    found.collect(&script.stmts, None);
    found
}

impl Checker<'_> {
    pub(super) fn unknown_name(&self, name: &str, span: Span, ctx: &Ctx) -> Diagnostic {
        let diag = self.diag(
            codes::UNKNOWN_NAME,
            span,
            format!("doge does not know the name {name}"),
        );
        self.explain_unknown(diag, name, span, ctx)
    }

    /// Add the likeliest reason `name`, used at `span`, is unknown: another
    /// language's word, a declaration later on or in another function, or a
    /// close name in scope. Otherwise, the hint to declare it.
    pub(super) fn explain_unknown(
        &self,
        diag: Diagnostic,
        name: &str,
        span: Span,
        ctx: &Ctx,
    ) -> Diagnostic {
        if let Some((_, doge, message)) = FOREIGN_NAMES.iter().find(|(word, ..)| *word == name) {
            return match doge {
                Some(doge) if *doge != "self" || ctx.locals.contains(*doge) => diag
                    .with_suggestion(self.lines, span, *doge, format!("{message}: write {doge}")),
                _ => diag.with_hint(*message),
            };
        }
        if let Some((at, label, hint)) = self.declared_elsewhere(name, span, ctx) {
            return diag.with_label(self.lines, at, label).with_hint(hint);
        }
        let keywords = ["true", "false", "none"];
        let in_scope = ctx
            .locals
            .iter()
            .chain(self.globals.iter().filter(|_| ctx.in_function))
            .map(String::as_str)
            .chain(crate::builtins::BUILTINS.iter().map(|b| b.name))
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
        ctx: &Ctx,
    ) -> Option<(Span, String, String)> {
        let found = self.declared.0.get(name)?;
        let visible = |d: &Declaration| d.owner.is_none_or(|owner| ctx.owners.contains(&owner));
        if let Some(later) = found
            .iter()
            .find(|d| visible(d) && d.span.start > span.start)
        {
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
        let other = found.iter().find(|d| !visible(d))?;
        Some((
            other.span,
            format!("{name} belongs to another function here"),
            "a function sees only its own names and the top level: pass it in as an argument"
                .to_string(),
        ))
    }

    /// A statement written in another language that parses as a doge expression:
    /// `print(x)`, `raise(x)`, `break`, when the name is not one of the script's.
    pub(super) fn foreign_statement(&self, expr: &Expr, ctx: &Ctx) -> Result<(), Diagnostic> {
        let (word, span, doge, args) = match expr {
            Expr::Ident { name, span } if name == "break" => (name, *span, "bork", None),
            Expr::Call {
                callee,
                args,
                kwargs,
                span,
            } if kwargs.is_empty() && args.len() == 1 => match callee.as_ref() {
                Expr::Ident { name, .. } if matches!(name.as_str(), "print" | "println") => {
                    (name, *span, "bark", Some(&args[0]))
                }
                Expr::Ident { name, .. } if matches!(name.as_str(), "raise" | "throw") => {
                    (name, *span, "bonk", Some(&args[0]))
                }
                _ => return Ok(()),
            },
            _ => return Ok(()),
        };
        if self.in_scope(word, ctx) {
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
