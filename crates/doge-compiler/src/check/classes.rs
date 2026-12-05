//! A class body's own rules: its constants, its display and equality hooks, and
//! a parent from another module; and `Class.NAME`, the constants it offers.

use super::resolve::{Resolver, Scope};
use super::*;
use crate::ast::FuncDefRef;
use crate::symbols::Class;

/// The display hook: `bark`, `str()`, and interpolation call it with no arguments.
const SHOW: &str = "show";
/// The equality hook: `==` calls it with the other value.
const EQUALS: &str = "equals";

impl Resolver<'_> {
    /// Everything about class `name`'s definition that needs the program: its
    /// parent, its constants against its methods and its ancestry's, and its hooks.
    pub(super) fn class_body(&self, name: &str, stmt: &Stmt, out: &mut Vec<Diagnostic>) {
        let Stmt::ObjDef {
            parent,
            methods,
            consts,
            ..
        } = stmt
        else {
            return;
        };
        let class = self
            .class(name)
            .expect("compiler bug: every top-level object is indexed");
        if let Some(parent) = parent.as_ref().filter(|p| p.module.is_some()) {
            if let Err(diag) = self.module_parent(name, parent) {
                out.push(diag);
            }
        }
        let mut seen: Vec<(&str, Span)> = Vec::new();
        for constant in consts {
            let Stmt::ConstDecl {
                name: own, span, ..
            } = constant
            else {
                continue;
            };
            if let Some(&(_, first)) = seen.iter().find(|(seen, _)| seen == own) {
                let message = format!("{name} already has a constant {own}");
                out.push(self.member_clash(*span, message, Some(first)));
                continue;
            }
            seen.push((own, *span));
            if let Err(diag) = self.error_attribute_member(class, (own, "constant", *span)) {
                out.push(diag);
            }
            if let Some((owner, _)) = self.index.resolve_method(class, own) {
                let message = format!(
                    "{own} is a method of {}, so a constant cannot take its name",
                    owner.name
                );
                out.push(self.member_clash(*span, message, None));
            }
        }
        let inherited = class.parent.and_then(|id| self.index.class(id));
        for def in methods.iter().filter_map(FuncDefRef::of) {
            if let Some(owner) = inherited.and_then(|p| self.index.resolve_const(p, def.name)) {
                let message = format!(
                    "{} is a constant of {}, so a method cannot take its name",
                    def.name, owner.name
                );
                out.push(self.member_clash(def.span, message, None));
            }
            if let Err(diag) = self.error_attribute_member(class, (def.name, "method", def.span)) {
                out.push(diag);
            }
            if let Err(diag) = self.hook(name, def) {
                out.push(diag);
            }
        }
        let top = Scope::default();
        for constant in consts {
            if let Stmt::ConstDecl { expr, .. } = constant {
                if let Err(diag) = self.expr(expr, &top) {
                    out.push(diag);
                }
            }
        }
    }

    /// A method and a constant of one class chain sharing a name.
    fn member_clash(&self, span: Span, message: String, first: Option<Span>) -> Diagnostic {
        let diag = self
            .diag(codes::DUPLICATE_NAME, span, message)
            .with_hint("pick a different name");
        match first {
            Some(first) => diag.with_label(self.lines, first, "first defined here"),
            None => diag,
        }
    }

    /// `show` takes no parameters and `equals` exactly one.
    fn hook(&self, class: &str, def: FuncDefRef) -> Result<(), Diagnostic> {
        let params = def.params;
        let count = params.params.len() + usize::from(params.vararg.is_some());
        match def.name {
            SHOW if count > 0 => Err(self
                .diag(
                    codes::SHOW_PARAMS,
                    def.span,
                    "show is the display hook, so it takes no parameters",
                )
                .with_hint(format!("drop the parameters, or rename the method: such {SHOW}:"))),
            EQUALS if count != 1 || params.vararg.is_some() => Err(self
                .diag(
                    codes::EQUALS_PARAMS,
                    def.span,
                    format!(
                        "equals is the equality hook, so {class}.equals takes exactly one parameter (the other value)"
                    ),
                )
                .with_hint(format!("such {EQUALS} much other:"))),
            _ => Ok(()),
        }
    }

    /// `many Sub much module.Class:` names a class of a user module this file
    /// imports.
    fn module_parent(&self, name: &str, parent: &Parent) -> Result<(), Diagnostic> {
        let module = parent.module.as_deref().unwrap_or_default();
        let span = parent.span;
        let unknown = |message: String, hint: String| {
            self.diag(codes::PARENT_UNKNOWN, span, message)
                .with_hint(hint)
        };
        let fid = match self.table().user_imports.get(module) {
            Some(&fid) => fid,
            None if self.table().stdlib_imports.contains_key(module) => {
                return Err(unknown(
                    format!("{module} is a built-in module, which defines no classes"),
                    format!("inherit from a class of a .doge file: many {name} much utils.Base:"),
                ));
            }
            None => {
                return Err(unknown(
                    format!(
                        "{name} inherits from {parent}, but this file imports no module {module}"
                    ),
                    format!("import it first: so {module}"),
                ));
            }
        };
        if self.index.class_in(fid, &parent.name).is_some() {
            return Ok(());
        }
        let classes = self.index.classes.iter().filter(|c| c.file_id == fid);
        let names: Vec<&str> = classes.map(|c| c.name.as_str()).collect();
        let hint = match crate::diagnostics::best_match(&parent.name, names.iter().copied()) {
            Some(close) => format!("did you mean {module}.{close}?"),
            None => format!(
                "check the name, or define many {}: in {module}",
                parent.name
            ),
        };
        Err(unknown(
            format!("{module} has no class {}", parent.name),
            hint,
        ))
    }

    /// `Class.NAME` read: a constant the class defines or inherits.
    pub(super) fn class_const(
        &self,
        class: &Class,
        label: &str,
        name: &str,
        span: Span,
    ) -> Result<(), Diagnostic> {
        if self.index.resolve_const(class, name).is_some() || !self.index.lineage_known(class) {
            return Ok(());
        }
        let diag = self.diag(
            codes::CLASS_CONST_UNKNOWN,
            span,
            format!("{label} has no constant {name}"),
        );
        if self.index.resolve_method(class, name).is_some() {
            let hint = format!("{name} is a method: call it on an instance of {label}");
            return Err(diag.with_hint(hint));
        }
        let consts = self.index.effective_consts(class);
        let names = consts.iter().map(|(name, _)| *name);
        Err(match crate::diagnostics::best_match(name, names) {
            Some(close) => diag.with_hint(format!("did you mean {label}.{close}?")),
            None => diag.with_hint(format!("define it in the class: so {name} = …")),
        })
    }

    /// `self.NAME = …` in code where `self` is an instance of a class with a
    /// constant `NAME`, or `Class.NAME = …`.
    pub(super) fn const_target(&self, target: &Expr, scope: &Scope) -> Result<(), Diagnostic> {
        let Expr::Attr { obj, name, span } = target else {
            return Ok(());
        };
        let on_self = matches!(&**obj, Expr::Ident { name, .. } if name == "self");
        let class = match self.named_class(obj) {
            Some((class, _)) => Some(class),
            None if on_self => scope.class.and_then(|id| self.index.class(id)),
            None => None,
        };
        let Some(owner) = class.and_then(|class| self.index.resolve_const(class, name)) else {
            return Ok(());
        };
        Err(self
            .diag(
                codes::CLASS_CONST_ASSIGN,
                *span,
                format!(
                    "{name} is a constant of {} and cannot be assigned",
                    owner.name
                ),
            )
            .with_hint("use a field with another name"))
    }
}
