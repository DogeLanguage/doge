//! Call sites: each callee resolved the way codegen resolves it, then its
//! arguments checked against what that callee accepts. A callee known at compile
//! time (a top-level function, a constructor, a module function) binds keyword
//! arguments and checks arity; anything reached through a value takes positional
//! arguments only.

use super::headlines::*;
use super::resolve::{Resolver, Scope};
use super::*;
use crate::diagnostics::arity_phrase;
use crate::stdlib::Module;

/// One call's arguments and the span its diagnostics point at.
#[derive(Clone, Copy)]
pub(super) struct CallSite<'s> {
    pub(super) args: &'s [Expr],
    pub(super) kwargs: &'s [(String, Expr)],
    pub(super) span: Span,
}

const DYNAMIC_CALLEE_HINT: &str = "call this by a known function name to use keyword arguments";

impl Resolver<'_> {
    pub(super) fn call<'s>(
        &self,
        callee: &'s Expr,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        match callee {
            Expr::Ident { name, .. } => self.call_name(name, site, scope),
            Expr::Attr { obj, name, .. } => {
                if let Expr::Ident { name: base, .. } = obj.as_ref() {
                    if let Some(module) = self.module(base, scope) {
                        let hint = format!("{base}.{name} takes positional arguments only");
                        self.positional_only(site, &hint)?;
                        return self.stdlib_call(base, module, name, site, scope);
                    }
                    if let Some(fid) = self.user_module(base, scope) {
                        return self.user_module_call(base, fid, name, site, scope);
                    }
                }
                self.positional_only(site, "pass these arguments positionally")?;
                self.expr(obj, scope)?;
                self.exprs(site.args, scope)
            }
            _ => {
                self.positional_only(site, DYNAMIC_CALLEE_HINT)?;
                self.expr(callee, scope)?;
                self.exprs(site.args, scope)
            }
        }
    }

    /// `name(…)`: a local (a nested function keeps its arity check), a builtin, a
    /// top-level function, a constructor, or a variable holding a function value.
    fn call_name<'s>(
        &self,
        name: &str,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        if scope.is_local(name) {
            match scope.nested.get(name) {
                Some(params) => {
                    self.positional_only(site, &format!("call {name} without keyword arguments"))?;
                    let got = site.args.len();
                    let too_many = params.max_positional().is_some_and(|max| got > max);
                    if got < params.required() || too_many {
                        return Err(self.arity_error(name, params, got, site.span));
                    }
                }
                None => self.positional_only(site, DYNAMIC_CALLEE_HINT)?,
            }
            return self.exprs(site.args, scope);
        }
        if let Some(builtin) = crate::builtins::builtin(name) {
            self.positional_only(site, &format!("{name} takes positional arguments only"))?;
            let got = site.args.len();
            if !builtin.accepts(got) {
                return Err(self
                    .diag(
                        site.span,
                        format!("{name} takes {}, got {got}", builtin.arity_phrase()),
                    )
                    .with_headline(ARITY)
                    .with_hint(builtin.hint));
            }
            return self.exprs(site.args, scope);
        }
        if let Some(params) = self.table().funcs.get(name) {
            return self.bind(name, params, site, scope);
        }
        if let Some(class) = self.class(name) {
            return self.bind(name, self.index.init_params(class), site, scope);
        }
        if let Some(member) = self.first_member(name, scope) {
            return Err(self
                .diag(site.span, format!("{name} is a module, not a function"))
                .with_headline(MODULE_CONFUSE)
                .with_hint(format!("call a member — {name}.{member}(…)")));
        }
        self.positional_only(site, DYNAMIC_CALLEE_HINT)?;
        self.exprs(site.args, scope)
    }

    /// `module.member(…)` on a stdlib module: the member must be a function, called
    /// with a count its table entry accepts.
    fn stdlib_call<'s>(
        &self,
        module_name: &str,
        module: &Module,
        member: &str,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let Some(func) = module.func(member) else {
            if module.const_expr(member).is_some() {
                return Err(self.constant_called(module_name, member, site.span));
            }
            return Err(self.unknown_member(module_name, member, module, site.span));
        };
        let got = site.args.len();
        let max = func.max_arity();
        if got < func.arity || got > max {
            let takes = arity_phrase(func.arity, Some(max));
            return Err(self
                .diag(
                    site.span,
                    format!("{module_name}.{member} takes {takes}, got {got}"),
                )
                .with_headline(ARITY)
                .with_hint(func.hint));
        }
        self.exprs(site.args, scope)
    }

    /// `utils.member(…)` on a user module: a constructor for one of its classes,
    /// or one of its functions, bound like a local call.
    fn user_module_call<'s>(
        &self,
        module_name: &str,
        fid: u32,
        member: &str,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let label = format!("{module_name}.{member}");
        if let Some(class) = self.index.class_in(fid, member) {
            return self.bind(&label, self.index.init_params(class), site, scope);
        }
        let table = self.index.file(fid);
        let Some(params) = table.funcs.get(member) else {
            if table.consts.contains(member) {
                return Err(self.constant_called(module_name, member, site.span));
            }
            return Err(self.unknown_user_member(module_name, fid, member, site.span));
        };
        self.bind(&label, params, site, scope)
    }

    /// `super.method(…)`: only inside a method of a class with a parent, naming a
    /// method some ancestor defines, called with a count that method accepts.
    pub(super) fn super_call<'s>(
        &self,
        method: &str,
        args: &'s [Expr],
        span: Span,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let Some(class) = scope.class.and_then(|id| self.index.class(id)) else {
            return Err(self
                .diag(span, "super only works inside a method")
                .with_headline("very super. much lost.")
                .with_hint("use super inside a method of a class with a parent"));
        };
        let Some(parent) = class.parent.and_then(|id| self.index.class(id)) else {
            let name = &class.name;
            return Err(self
                .diag(span, format!("{name} has no parent to call super on"))
                .with_headline("very super. much orphan.")
                .with_hint(format!("give it a parent — many {name} much Parent:")));
        };
        let Some((def, params)) = self.index.resolve_method(parent, method) else {
            return Err(self
                .diag(
                    span,
                    format!("no parent of {} has a method {method}", class.name),
                )
                .with_headline("very super. much unknown.")
                .with_hint(format!("check the method name — super.{method}(…)")));
        };
        let site = CallSite {
            args,
            kwargs: &[],
            span,
        };
        self.bind(&format!("{}.{method}", def.name), params, site, scope)
    }

    /// Bind a call's arguments to a known header the way the call will run: each
    /// parameter from a positional, a keyword, or its default, surplus positionals
    /// into the variadic. Arguments are checked in the order they evaluate.
    fn bind<'s>(
        &self,
        label: &str,
        params: &Params,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let n = params.params.len();
        let given = site.args.len() + site.kwargs.len();
        if !params.has_vararg() && site.args.len() > n {
            return Err(self.arity_error(label, params, given, site.span));
        }
        if site.kwargs.is_empty() && site.args.len() < params.required() {
            return Err(self.arity_error(label, params, given, site.span));
        }
        self.exprs(site.args, scope)?;

        let mut filled: Vec<bool> = (0..n).map(|i| i < site.args.len()).collect();
        for (kname, kexpr) in site.kwargs {
            let Some(idx) = params.params.iter().position(|p| &p.name == kname) else {
                let detail = if params.vararg.as_deref() == Some(kname.as_str()) {
                    format!("{kname} is the many parameter and cannot be given by keyword")
                } else {
                    format!("{label} has no parameter {kname}")
                };
                return Err(self
                    .diag(site.span, detail)
                    .with_headline("very keyword. much unknown.")
                    .with_hint(params.render(label)));
            };
            if filled[idx] {
                return Err(self
                    .diag(site.span, format!("{label} got parameter {kname} twice"))
                    .with_headline("very keyword. much repeat.")
                    .with_hint(params.render(label)));
            }
            filled[idx] = true;
            self.expr(kexpr, scope)?;
        }
        let unfilled = params
            .params
            .iter()
            .zip(&filled)
            .any(|(param, filled)| !filled && param.default.is_none());
        if unfilled {
            return Err(self.arity_error(label, params, given, site.span));
        }
        Ok(())
    }

    /// Keyword arguments need a callee known at compile time; `hint` says what to
    /// do instead at this kind of call.
    fn positional_only(&self, site: CallSite, hint: &str) -> Result<(), Diagnostic> {
        if site.kwargs.is_empty() {
            return Ok(());
        }
        Err(self
            .diag(
                site.span,
                "keyword arguments only work when doge knows the function at compile time",
            )
            .with_headline(KEYWORD_DYNAMIC)
            .with_hint(hint))
    }

    fn arity_error(&self, label: &str, params: &Params, got: usize, span: Span) -> Diagnostic {
        let takes = arity_phrase(params.required(), params.max_positional());
        self.diag(span, format!("{label} takes {takes}, got {got}"))
            .with_headline(ARITY)
            .with_hint(params.render(label))
    }

    fn constant_called(&self, module_name: &str, member: &str, span: Span) -> Diagnostic {
        self.diag(
            span,
            format!("{module_name}.{member} is a constant, not a function"),
        )
        .with_headline(MODULE_CONFUSE)
        .with_hint(format!("use it as a value — bark {module_name}.{member}"))
    }
}
