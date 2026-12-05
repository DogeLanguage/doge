//! Call sites: each callee resolved the way codegen resolves it, then its
//! arguments checked against what that callee accepts. A callee known at compile
//! time (a function, a constructor, a builtin, a stdlib function) binds keyword
//! arguments and checks arity here; anything reached through a value binds them
//! when the call runs.

use super::resolve::{Import, Resolver, Scope};
use super::*;
use crate::ast::Res;
use crate::keywords::lookup;
use crate::stdlib::{Module, Successor};
use crate::symbols::Class;
use crate::token::TokenKind;

/// One call's arguments and the span its diagnostics point at.
#[derive(Clone, Copy)]
pub(super) struct CallSite<'s> {
    pub(super) args: &'s [Expr],
    pub(super) kwargs: &'s [(String, Expr)],
    pub(super) span: Span,
}

impl CallSite<'_> {
    /// Whether a `many` spread passes some of the arguments.
    pub(super) fn spreads(&self) -> bool {
        self.args
            .iter()
            .any(|arg| matches!(arg, Expr::Spread { .. }))
    }

    /// How many arguments are written without a spread.
    pub(super) fn fixed(&self) -> usize {
        self.args
            .iter()
            .filter(|arg| !matches!(arg, Expr::Spread { .. }))
            .count()
    }

    /// How many arguments come before the first spread: the positions known
    /// before the call runs.
    pub(super) fn lead(&self) -> usize {
        self.args
            .iter()
            .take_while(|arg| !matches!(arg, Expr::Spread { .. }))
            .count()
    }

    pub(super) fn keyword_names(&self) -> Vec<&str> {
        self.kwargs.iter().map(|(name, _)| name.as_str()).collect()
    }
}

impl Resolver<'_> {
    pub(super) fn call<'s>(
        &self,
        callee: &'s Expr,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        match callee {
            Expr::Ident { name, res, .. } => self.call_name(name, *res, site, scope),
            Expr::Attr { obj, name, span } => {
                let member = (name.as_str(), *span);
                match self.import(obj) {
                    Some((base, Import::Stdlib(module))) => {
                        return self.stdlib_call(base, module, member, site, scope);
                    }
                    Some((base, Import::User(fid))) => {
                        return self.user_module_call(base, fid, member, site, scope);
                    }
                    None => {}
                }
                if let Some((class, label)) = self.named_class(obj) {
                    self.class_const(class, &label, name, site.span)?;
                }
                self.expr(obj, scope)?;
                self.arguments(site, scope)
            }
            _ => {
                self.expr(callee, scope)?;
                self.arguments(site, scope)
            }
        }
    }

    /// Every argument of a call that binds when it runs, in written order.
    pub(super) fn arguments<'s>(
        &self,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        self.exprs(site.args, scope)?;
        site.kwargs
            .iter()
            .try_for_each(|(_, value)| self.expr(value, scope))
    }

    /// `name(…)`: a local (a nested function keeps its arity check), a builtin, a
    /// top-level function, a constructor, or a variable holding a function value.
    fn call_name<'s>(
        &self,
        name: &str,
        res: Res,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        if res.is_frame() {
            return match scope.nested.get(name) {
                Some(params) => self.bind(name, params, site, scope),
                None => self.arguments(site, scope),
            };
        }
        let builtin = match res {
            Res::Builtin(at) => crate::builtins::BUILTINS.get(at as usize),
            _ => None,
        };
        if let Some(builtin) = builtin {
            self.bind_native(builtin.name, builtin.signature(), builtin.hint, site, scope)?;
            if builtin.name == "isa" && !site.spreads() {
                return self.isa_class(site);
            }
            return Ok(());
        }
        if let (Res::Function(_), Some(params)) = (res, self.table().funcs.get(name)) {
            return self.bind(name, params, site, scope);
        }
        if let (Res::Class, Some(class)) = (res, self.class(name)) {
            return self.construct(name, class, site, scope);
        }
        if let (Res::Module, Some(member)) = (res, self.first_member(name)) {
            return Err(self
                .diag(
                    codes::MODULE_MISUSE,
                    site.span,
                    format!("{name} is a module, not a function"),
                )
                .with_hint(format!("call a member: {name}.{member}(…)")));
        }
        self.arguments(site, scope)
    }

    /// `module.member(…)` on a stdlib module: the member must be a function, its
    /// arguments bound to what its table entry accepts.
    fn stdlib_call<'s>(
        &self,
        module_name: &str,
        module: &Module,
        (member, attr): (&str, Span),
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let Some(func) = module.func(member) else {
            if module.const_fn(member).is_some() {
                return Err(self.constant_called(module_name, member, site.span));
            }
            return Err(self.unknown_member(module_name, member, module, attr));
        };
        let label = format!("{module_name}.{member}");
        self.bind_native(&label, func.signature(), func.hint, site, scope)?;
        if let Some(successor) = func.successor {
            self.deprecated_call(module_name, member, successor, site);
        }
        Ok(())
    }

    /// A call to a deprecated member: a warning whose fix is the same call in
    /// its successor's form.
    fn deprecated_call(
        &self,
        module_name: &str,
        member: &str,
        successor: Successor,
        site: CallSite,
    ) {
        let arg = |at: usize| self.operand(&site.args[at]);
        let rest = || {
            site.args[1..]
                .iter()
                .map(|arg| self.text(arg.span()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let rewrite = match successor {
            Successor::Method(method) | Successor::MethodExcept(method, _) => {
                format!("{}.{method}({})", arg(0), rest())
            }
            Successor::In if self.loose(site.span) => format!("{} in {}", arg(1), arg(0)),
            Successor::In => format!("({} in {})", arg(1), arg(0)),
            Successor::Builtin(builtin) => {
                let items: Vec<&str> = site.args.iter().map(|arg| self.text(arg.span())).collect();
                format!("{builtin}([{}])", items.join(", "))
            }
        };
        let diag = self.diag(
            codes::DEPRECATED_MEMBER,
            site.span,
            format!("{module_name}.{member} is deprecated and will be removed in the next release"),
        );
        let fix = if rewrite.contains('\n') || site.spreads() {
            match successor {
                Successor::In => "test it with in: needle in text".to_string(),
                Successor::Method(method) | Successor::MethodExcept(method, _) => {
                    format!("call the method {method} on the first argument instead")
                }
                Successor::Builtin(builtin) => {
                    format!("call the builtin {builtin} on a List of the arguments instead")
                }
            }
        } else {
            format!("write {rewrite}")
        };
        let diag = match successor {
            Successor::MethodExcept(_, note) => diag.with_hint(format!("{fix}, but {note}")),
            Successor::Method(_) | Successor::In | Successor::Builtin(_) if !site.spreads() => {
                diag.with_suggestion(self.lines, site.span, rewrite, fix)
            }
            Successor::Method(_) | Successor::In | Successor::Builtin(_) => diag.with_hint(fix),
        };
        self.warnings.borrow_mut().push(diag);
    }

    /// `expr`'s source text, bracketed unless it binds tighter than any operator,
    /// so it can stand as a method's receiver or an operand of `in`.
    fn operand(&self, expr: &Expr) -> String {
        let text = self.text(expr.span());
        match expr {
            Expr::Str { .. }
            | Expr::StrInterp { .. }
            | Expr::Bool { .. }
            | Expr::None { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Dict { .. }
            | Expr::Call { .. }
            | Expr::Index { .. }
            | Expr::Slice { .. }
            | Expr::Attr { .. }
            | Expr::SuperCall { .. } => text.to_string(),
            _ => format!("({text})"),
        }
    }

    fn text(&self, span: Span) -> &str {
        self.source
            .get(span.start as usize..span.end as usize)
            .expect("compiler bug: a span lies inside its own source")
    }

    /// Whether a comparison can replace the expression at `span` without
    /// brackets: it is a whole value (a statement's, an argument, an item, a
    /// hole) or an operand of `and`, `or`, `not`, or a ternary. Anywhere else
    /// keeps the brackets.
    fn loose(&self, span: Span) -> bool {
        let before = self
            .source
            .get(..span.start as usize)
            .unwrap_or_default()
            .trim_end_matches([' ', '\t']);
        let after = self
            .source
            .get(span.end as usize..)
            .unwrap_or_default()
            .trim_start_matches([' ', '\t']);
        let word_before = before
            .get(before.trim_end_matches(is_name_char).len()..)
            .and_then(lookup);
        let word_after = after
            .get(..after.len() - after.trim_start_matches(is_name_char).len())
            .and_then(lookup);
        let opens = before.is_empty()
            || before.ends_with(['(', '[', '{', ',', ':', '\n'])
            || before
                .strip_suffix('=')
                .is_some_and(|rest| !rest.ends_with(['=', '!', '<', '>']))
            || matches!(
                word_before,
                Some(
                    TokenKind::Bark
                        | TokenKind::Return
                        | TokenKind::If
                        | TokenKind::Elif
                        | TokenKind::While
                        | TokenKind::And
                        | TokenKind::Or
                        | TokenKind::Not
                        | TokenKind::Else
                )
            );
        let closes = after.is_empty()
            || after.starts_with([')', ']', '}', ',', ':', '#', '\n', '\r'])
            || matches!(
                word_after,
                Some(TokenKind::And | TokenKind::Or | TokenKind::If | TokenKind::Else)
            );
        opens && closes
    }

    /// `utils.member(…)` on a user module: a constructor for one of its classes,
    /// one of its functions, bound like a local call, or a call through the value
    /// of one of its constants.
    fn user_module_call<'s>(
        &self,
        module_name: &str,
        fid: u32,
        (member, attr): (&str, Span),
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let label = format!("{module_name}.{member}");
        if let Some(class) = self.index.class_in(fid, member) {
            return self.construct(&label, class, site, scope);
        }
        let table = self.index.file(fid);
        let Some(params) = table.funcs.get(member) else {
            if table.plain_consts.contains(member) {
                return Err(self.constant_called(module_name, member, site.span));
            }
            if table.consts.contains(member) {
                return self.arguments(site, scope);
            }
            return Err(self.unknown_user_member(module_name, fid, member, attr));
        };
        self.bind(&label, params, site, scope)
    }

    /// A call that constructs `class`, bound against its `init`, unless a parent
    /// that does not resolve may be the one defining it.
    fn construct<'s>(
        &self,
        label: &str,
        class: &Class,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        if !self.index.lineage_known(class) {
            return self.arguments(site, scope);
        }
        self.bind(label, self.index.init_params(class), site, scope)
    }

    /// `super.method(…)`: only inside a method of a class with a parent, naming a
    /// method some ancestor defines, called with a count that method accepts.
    pub(super) fn super_call<'s>(
        &self,
        method: &str,
        site: CallSite<'s>,
        scope: &Scope<'s>,
    ) -> Result<(), Diagnostic> {
        let span = site.span;
        let Some(class) = scope.class.and_then(|id| self.index.class(id)) else {
            if let Some(what) = scope.rebound_by {
                return Err(self
                    .diag(
                        codes::SUPER_OUTSIDE_METHOD,
                        span,
                        format!("super calls on the method's self, which {what} hides with its own self"),
                    )
                    .with_hint("rename the self that hides the method's"));
            }
            return Err(self
                .diag(
                    codes::SUPER_OUTSIDE_METHOD,
                    span,
                    "super only works inside a method",
                )
                .with_hint("use super inside a method of a class with a parent"));
        };
        if !self.index.lineage_known(class) {
            return self.arguments(site, scope);
        }
        let Some(parent) = class.parent.and_then(|id| self.index.class(id)) else {
            let name = &class.name;
            return Err(self
                .diag(
                    codes::SUPER_WITHOUT_PARENT,
                    span,
                    format!("{name} has no parent to call super on"),
                )
                .with_hint(format!("give it a parent: many {name} much Parent:")));
        };
        let Some((def, params)) = self.index.resolve_method(parent, method) else {
            let named = self.super_method_at(span, method);
            let diag = self.diag(
                codes::SUPER_UNKNOWN_METHOD,
                named.unwrap_or(span),
                format!("no parent of {} has a method {method}", class.name),
            );
            let methods = self.index.effective_methods(parent);
            let names: Vec<&str> = methods.iter().map(|(name, ..)| *name).collect();
            let close = crate::diagnostics::best_match(method, names.iter().copied());
            return Err(match (close, named) {
                (Some(close), Some(at)) => diag.with_suggestion(
                    self.lines,
                    at,
                    close,
                    format!("did you mean super.{close}(…)?"),
                ),
                (Some(close), None) => diag.with_hint(format!("did you mean super.{close}(…)?")),
                (None, _) if names.is_empty() => diag.with_hint(format!(
                    "{} has no methods: define such {method}: … wow in it",
                    parent.name
                )),
                (None, _) => diag.with_hint(format!(
                    "super reaches the methods of {}: {}",
                    parent.name,
                    names.join(", ")
                )),
            });
        };
        self.bind(&format!("{}.{method}", def.name), params, site, scope)
    }

    /// Where `method` is written in the `super.method(…)` at `span`.
    fn super_method_at(&self, span: Span, method: &str) -> Option<Span> {
        let text = self.source.get(span.start as usize..)?;
        let name = text
            .strip_prefix("super")?
            .trim_start_matches([' ', '\t'])
            .strip_prefix('.')?
            .trim_start_matches([' ', '\t']);
        if !name.starts_with(method) {
            return None;
        }
        let skipped = text.len() - name.len();
        Some(Span::on_line(
            span.line,
            span.col as usize + text[..skipped].chars().count(),
            span.start as usize + skipped,
            method.chars().count(),
            method.len(),
        ))
    }

    fn constant_called(&self, module_name: &str, member: &str, span: Span) -> Diagnostic {
        self.diag(
            codes::MODULE_MISUSE,
            span,
            format!("{module_name}.{member} is a constant, not a function"),
        )
        .with_hint(format!("use it as a value: bark {module_name}.{member}"))
    }
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
