//! Binding a call's arguments to what its callee accepts: a known header (a
//! function, a constructor, a method `super` reaches) or a builtin's or stdlib
//! function's table entry, and the diagnostics when they do not bind.

use super::calls::CallSite;
use super::resolve::{Resolver, Scope};
use super::*;
use crate::ast::{BindError, Res};
use crate::builtins::NativeSignature;
use crate::diagnostics::arity_phrase;

/// What a binding error names: the callee, its call shape, the parameter names
/// a keyword may take, and the accepted argument count.
struct Callee<'n> {
    label: &'n str,
    signature: String,
    names: Vec<&'n str>,
    takes: String,
}

impl Resolver<'_> {
    /// Bind a call's arguments to a known header the way the call will run
    /// ([`Params::bind_plan`]).
    pub(super) fn bind<'s>(
        &self,
        label: &str,
        params: &Params,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let callee = Callee {
            label,
            signature: params.render(label),
            names: params
                .params
                .iter()
                .map(|param| param.name.as_str())
                .collect(),
            takes: arity_phrase(params.required(), params.max_positional()),
        };
        let names = site.keyword_names();
        let err = if site.spreads() {
            self.spread_arity(&callee, params.max_positional(), site)?;
            keyword_error(params.bind_plan(site.lead(), &names).err())
        } else {
            params.bind_plan(site.args.len(), &names).err()
        };
        self.check_bound(err, &callee, site, scope)
    }

    /// A call with a `many` spread binds when it runs, so here the arguments
    /// written without one only have to fit the most the callee takes (`max`,
    /// `None` for no limit).
    fn spread_arity(
        &self,
        callee: &Callee,
        max: Option<usize>,
        site: CallSite,
    ) -> Result<(), Diagnostic> {
        let fixed = site.fixed();
        match max {
            Some(max) if fixed > max => Err(self
                .diag(
                    codes::ARITY,
                    site.span,
                    format!(
                        "{} takes {}, got at least {fixed}",
                        callee.label, callee.takes
                    ),
                )
                .with_hint(callee.signature.clone())),
            _ => Ok(()),
        }
    }

    /// A builtin's or stdlib function's call, bound by
    /// [`NativeSignature::bind`]; `hint` is its call shape.
    pub(super) fn bind_native<'s>(
        &self,
        label: &str,
        signature: NativeSignature,
        hint: &str,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let callee = Callee {
            label,
            signature: hint.to_string(),
            names: signature.keywords().to_vec(),
            takes: arity_phrase(signature.required, signature.max()),
        };
        let names = site.keyword_names();
        let err = if site.spreads() {
            self.spread_arity(&callee, signature.max(), site)?;
            keyword_error(signature.bind(site.lead(), &names).err())
        } else {
            signature.bind(site.args.len(), &names).err()
        };
        self.check_bound(err, &callee, site, scope)
    }

    /// `isa(x, cls)` whose `cls` is plainly no class: a literal, or the name of
    /// a function. A value is checked when the call runs.
    pub(super) fn isa_class(&self, site: CallSite) -> Result<(), Diagnostic> {
        let Some(class) = site.args.get(1) else {
            return Ok(());
        };
        let got = match class {
            Expr::Int { .. } => "an Int",
            Expr::Float { .. } => "a Float",
            Expr::Str { .. } | Expr::StrInterp { .. } => "a Str",
            Expr::Bool { .. } => "a Bool",
            Expr::None { .. } => "a None",
            Expr::List { .. } => "a List",
            Expr::Dict { .. } => "a Dict",
            Expr::Set { .. } => "a Set",
            Expr::Ident {
                res: Res::Function(_) | Res::Builtin(_),
                ..
            } => "a Function",
            _ => return Ok(()),
        };
        Err(self
            .diag(
                codes::ISA_NOT_A_CLASS,
                class.span(),
                format!("isa needs a class as its second argument, got {got}"),
            )
            .with_hint("for built-in types compare names: type(x) == \"Int\""))
    }

    /// Reports a binding error once the arguments written before the failing one
    /// are checked: none for surplus positionals or a short positional-only call,
    /// the positionals and earlier keywords for a keyword error, and all of them
    /// when a keyword call leaves a parameter unfilled.
    fn check_bound<'s>(
        &self,
        err: Option<BindError>,
        callee: &Callee,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let checked_kwargs = match &err {
            None => Some(site.kwargs.len()),
            Some(BindError::TooMany { .. }) => None,
            Some(BindError::TooFew { .. }) if site.kwargs.is_empty() => None,
            Some(BindError::TooFew { .. } | BindError::Missing { .. }) => Some(site.kwargs.len()),
            Some(
                BindError::UnknownKw { index, .. }
                | BindError::VarargKw { index, .. }
                | BindError::Repeated { index, .. }
                | BindError::PositionalOnly { index, .. },
            ) => Some(*index),
        };
        if let Some(checked) = checked_kwargs {
            self.exprs(site.args, scope)?;
            for (_, kexpr) in &site.kwargs[..checked] {
                self.expr(kexpr, scope)?;
            }
        }
        let Some(err) = err else {
            return Ok(());
        };
        let code = match err {
            BindError::TooMany { .. } | BindError::TooFew { .. } | BindError::Missing { .. } => {
                codes::ARITY
            }
            BindError::UnknownKw { .. }
            | BindError::VarargKw { .. }
            | BindError::PositionalOnly { .. } => codes::KEYWORD_UNKNOWN,
            BindError::Repeated { .. } => codes::KEYWORD_REPEAT,
        };
        let keyword = match &err {
            BindError::UnknownKw { index, .. }
            | BindError::VarargKw { index, .. }
            | BindError::Repeated { index, .. }
            | BindError::PositionalOnly { index, .. } => site
                .kwargs
                .get(*index)
                .and_then(|(name, value)| keyword_before(self.source, value.span(), name)),
            _ => None,
        };
        let message = err.describe(callee.label, || callee.takes.clone());
        let diag = self.diag(code, keyword.unwrap_or(site.span), message);
        let close = match &err {
            BindError::UnknownKw { name, .. } => {
                crate::diagnostics::best_match(name, callee.names.iter().copied())
            }
            _ => None,
        };
        Err(match (close, keyword) {
            (Some(close), Some(at)) => diag.with_suggestion(
                self.lines,
                at,
                close,
                format!("did you mean {close}? {}", callee.signature),
            ),
            (Some(close), None) => {
                diag.with_hint(format!("did you mean {close}? {}", callee.signature))
            }
            (None, _) => diag.with_hint(callee.signature.clone()),
        })
    }
}

/// Of the errors binding only the arguments before a call's first spread, the
/// ones the spread cannot mend: each names a keyword that fails whatever the
/// spread holds.
fn keyword_error(err: Option<BindError>) -> Option<BindError> {
    let mendable = |err: &BindError| {
        matches!(
            err,
            BindError::TooMany { .. } | BindError::TooFew { .. } | BindError::Missing { .. }
        )
    };
    err.filter(|err| !mendable(err))
}

/// Where the keyword `name` is written in `name = value`, `value` at `value`:
/// on the value's line, with only spaces around the `=`. `None` when the
/// source does not read that way there, such as with a line break in between.
fn keyword_before(source: &str, value: Span, name: &str) -> Option<Span> {
    let value_start = value.start as usize;
    let before = source.get(..value_start)?;
    let head = before
        .trim_end_matches([' ', '\t'])
        .strip_suffix('=')?
        .trim_end_matches([' ', '\t']);
    let start = head.strip_suffix(name)?.len();
    let joined = head[..start]
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || c == '_');
    if joined {
        return None;
    }
    let gap = source[start..value_start].chars().count();
    let col = (value.col as usize).checked_sub(gap)?;
    Some(Span::on_line(
        value.line,
        col,
        start,
        name.chars().count(),
        name.len(),
    ))
}
