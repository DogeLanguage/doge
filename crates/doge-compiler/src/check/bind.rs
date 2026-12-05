//! Binding a call's arguments to what its callee accepts: a known header (a
//! top-level function, a constructor, a module function) or a builtin's table
//! entry, and the diagnostics when they do not bind.

use super::calls::CallSite;
use super::resolve::{Resolver, Scope};
use super::*;
use crate::ast::{BindError, Res};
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
        let takes = || arity_phrase(params.required(), params.max_positional());
        if site.spreads() {
            let signature = params.render(label);
            self.spread_arity(label, params.max_positional(), &takes, &signature, site)?;
            return self.exprs(site.args, scope);
        }
        let names: Vec<&str> = site.kwargs.iter().map(|(name, _)| name.as_str()).collect();
        let err = params.bind_plan(site.args.len(), &names).err();
        let callee = Callee {
            label,
            signature: params.render(label),
            names: params
                .params
                .iter()
                .map(|param| param.name.as_str())
                .collect(),
            takes: takes(),
        };
        self.check_bound(err, &callee, site, scope)
    }

    /// A call with a `many` spread binds when it runs, so here the arguments
    /// written without one only have to fit the most the callee takes (`max`,
    /// `None` for no limit).
    pub(super) fn spread_arity(
        &self,
        label: &str,
        max: Option<usize>,
        takes: &dyn Fn() -> String,
        signature: &str,
        site: CallSite,
    ) -> Result<(), Diagnostic> {
        let fixed = site.fixed();
        match max {
            Some(max) if fixed > max => Err(self
                .diag(
                    codes::ARITY,
                    site.span,
                    format!("{label} takes {}, got at least {fixed}", takes()),
                )
                .with_hint(signature.to_string())),
            _ => Ok(()),
        }
    }

    /// A builtin's call, bound by [`crate::builtins::BuiltinFn::bind`].
    pub(super) fn bind_builtin<'s>(
        &self,
        builtin: &crate::builtins::BuiltinFn,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        if builtin.keywords().is_empty() {
            let hint = format!("{} takes positional arguments only", builtin.name);
            self.positional_only(site, &hint)?;
        }
        if site.spreads() {
            let max =
                (builtin.max_arity != crate::builtins::ANY_COUNT).then_some(builtin.max_arity);
            let takes = || builtin.arity_phrase();
            self.spread_arity(builtin.name, max, &takes, builtin.hint, site)?;
            return self.exprs(site.args, scope);
        }
        let names: Vec<&str> = site.kwargs.iter().map(|(name, _)| name.as_str()).collect();
        let err = builtin.bind(site.args.len(), &names).err();
        let callee = Callee {
            label: builtin.name,
            signature: builtin.hint.to_string(),
            names: builtin.keywords().to_vec(),
            takes: builtin.arity_phrase(),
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
            Some(BindError::TooFew { .. }) => Some(site.kwargs.len()),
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
            BindError::TooMany { .. } | BindError::TooFew { .. } => codes::ARITY,
            BindError::UnknownKw { .. }
            | BindError::VarargKw { .. }
            | BindError::PositionalOnly { .. } => codes::KEYWORD_UNKNOWN,
            BindError::Repeated { .. } => codes::KEYWORD_REPEAT,
        };
        let close = match &err {
            BindError::UnknownKw { name, .. } => {
                crate::diagnostics::best_match(name, callee.names.iter().copied())
            }
            _ => None,
        };
        let hint = match close {
            Some(close) => format!("did you mean {close}? {}", callee.signature),
            None => callee.signature.clone(),
        };
        let message = err.describe(callee.label, || callee.takes.clone());
        Err(self.diag(code, site.span, message).with_hint(hint))
    }
}
