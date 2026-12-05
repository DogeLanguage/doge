//! The rules of `Error` classes: what `bonk` may raise, and the attributes doge
//! keeps on every `Error`.

use super::resolve::{Import, Resolver, Scope};
use super::*;
use crate::ast::Res;
use crate::symbols::{Class, ERROR_ATTRIBUTES};

impl Resolver<'_> {
    /// `bonk Shibe` names a class, not an error (E0509); `bonk Shibe(…)` of a
    /// class that does not inherit `Error` raises a plain `Bonk` (W0501).
    pub(super) fn bonk_operand(&self, expr: &Expr) -> Result<(), Diagnostic> {
        if let Some((class, label)) = self.named_class(expr) {
            return Err(self.bonk_class(class, &label, expr.span()));
        }
        if let Expr::Call { callee, span, .. } = expr {
            if let Some((class, _)) = self.named_class(callee) {
                if self.index.error_kind(class).is_none() {
                    let warning = self.bonk_plain(class, *span);
                    self.warnings.borrow_mut().push(warning);
                }
            }
        }
        Ok(())
    }

    /// The class `expr` names, with the name as written: `Shibe`, or a module's
    /// `util.Shibe`.
    pub(super) fn named_class(&self, expr: &Expr) -> Option<(&Class, String)> {
        match expr {
            Expr::Ident {
                name,
                res: Res::Class,
                ..
            } => Some((self.class(name)?, name.clone())),
            Expr::Attr { obj, name, .. } => match self.import(obj)? {
                (base, Import::User(fid)) => {
                    Some((self.index.class_in(fid, name)?, format!("{base}.{name}")))
                }
                (_, Import::Stdlib(_)) => None,
            },
            _ => None,
        }
    }

    fn bonk_class(&self, class: &Class, label: &str, span: Span) -> Diagnostic {
        let diag = self.diag(
            codes::BONK_CLASS,
            span,
            format!("bonk raises an error value, and {label} is the class itself"),
        );
        let params = self.index.init_params(class);
        if params.required() == 0 {
            let built = format!("{label}()");
            return diag.with_suggestion(
                self.lines,
                span,
                built.clone(),
                format!("build one: bonk {built}"),
            );
        }
        let needed: Vec<&str> = params
            .params
            .iter()
            .filter(|param| param.default.is_none())
            .map(|param| param.name.as_str())
            .collect();
        diag.with_hint(format!("build one: bonk {label}({})", needed.join(", ")))
    }

    /// The fix makes the root of `class`'s family inherit `Error`, in place when
    /// this file defines it.
    fn bonk_plain(&self, class: &Class, span: Span) -> Diagnostic {
        let diag = self.diag(
            codes::BONK_PLAIN,
            span,
            format!(
                "{} does not inherit Error, so bonk raises a plain Bonk and its fields are lost",
                class.name
            ),
        );
        let root = self.index.ancestry(class).last().unwrap_or(class);
        let header = format!("many {} much Error", root.name);
        let hint = format!("make {} an Error: {header}:", root.name);
        if root.file_id == self.file_id && root.header != Span::default() {
            diag.with_suggestion(self.lines, root.header, header, hint)
        } else {
            diag.with_hint(hint)
        }
    }

    /// `self.type = …` where `self` is an `Error` (E0510): doge keeps those
    /// attributes itself.
    pub(super) fn error_attribute_target(
        &self,
        target: &Expr,
        scope: &Scope,
    ) -> Result<(), Diagnostic> {
        let Expr::Attr { obj, name, span } = target else {
            return Ok(());
        };
        let on_self = matches!(&**obj, Expr::Ident { name, .. } if name == "self");
        let error_self = scope
            .class
            .and_then(|id| self.index.class(id))
            .is_some_and(|class| self.index.error_kind(class).is_some());
        if !(error_self && on_self && ERROR_ATTRIBUTES.contains(&name.as_str())) {
            return Ok(());
        }
        Err(self
            .diag(
                codes::ERROR_READONLY,
                *span,
                format!("{name} is set by doge on every Error and cannot be assigned"),
            )
            .with_hint("pick another field name, such as self.kind"))
    }

    /// A constant or method of an `Error` class named like an attribute doge keeps
    /// on every Error (E0510): reading `err.hint` would never reach it.
    pub(super) fn error_attribute_member(
        &self,
        class: &Class,
        (name, what, span): (&str, &str, Span),
    ) -> Result<(), Diagnostic> {
        if !ERROR_ATTRIBUTES.contains(&name) || self.index.error_kind(class).is_none() {
            return Ok(());
        }
        Err(self
            .diag(
                codes::ERROR_READONLY,
                span,
                format!(
                    "{name} is set by doge on every Error, so {} cannot have a {what} {name}",
                    class.name
                ),
            )
            .with_hint("pick another name, such as kind"))
    }
}
