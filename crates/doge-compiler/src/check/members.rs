//! Lookups the resolver checks names against: the file's table, its classes,
//! its imports, and the members a module offers.

use super::resolve::{Import, Resolver};
use super::*;
use crate::ast::Res;
use crate::stdlib::Module;
use crate::symbols::{Class, FileTable};

impl Resolver<'_> {
    pub(super) fn table(&self) -> &FileTable {
        self.index.file(self.file_id)
    }

    pub(super) fn class(&self, name: &str) -> Option<&Class> {
        self.index.class_named(self.file_id, name)
    }

    /// The module `expr` names, when it is a name the resolver bound to one.
    pub(super) fn import<'e>(&self, expr: &'e Expr) -> Option<(&'e str, Import)> {
        let Expr::Ident {
            name,
            res: Res::Module,
            ..
        } = expr
        else {
            return None;
        };
        let table = self.table();
        let found = match table.stdlib_imports.get(name) {
            Some(module) => Import::Stdlib(module),
            None => Import::User(*table.user_imports.get(name)?),
        };
        Some((name, found))
    }

    /// The first member of the module imported as `name`. Drives the "module,
    /// not a value/function" hints.
    pub(super) fn first_member(&self, name: &str) -> Option<String> {
        if let Some(module) = self.table().stdlib_imports.get(name) {
            return Some(module.first_member().to_string());
        }
        let fid = self.table().user_imports.get(name)?;
        Some(
            self.index
                .file(*fid)
                .members
                .first()
                .cloned()
                .unwrap_or_default(),
        )
    }

    /// The "module has no member" diagnostic, listing the members it does have.
    pub(super) fn unknown_member(
        &self,
        module_name: &str,
        member: &str,
        module: &Module,
        span: Span,
    ) -> Diagnostic {
        let diag = self.diag(
            codes::MODULE_UNKNOWN_MEMBER,
            span,
            format!("{module_name} has no member {member}"),
        );
        self.suggest_member(
            diag,
            module_name,
            member,
            module.member_names(),
            &module.members(),
        )
    }

    /// The fix for `module.member` naming no member: the close one, else the
    /// whole list.
    fn suggest_member<'m>(
        &self,
        diag: Diagnostic,
        module_name: &str,
        member: &str,
        names: impl IntoIterator<Item = &'m str>,
        listed: &str,
    ) -> Diagnostic {
        match crate::diagnostics::best_match(member, names) {
            Some(close) => diag.with_hint(format!("did you mean {module_name}.{close}?")),
            None => diag.with_hint(format!("{module_name} has: {listed}")),
        }
    }

    /// The "module has no member" diagnostic for a user module.
    pub(super) fn unknown_user_member(
        &self,
        module_name: &str,
        fid: u32,
        member: &str,
        span: Span,
    ) -> Diagnostic {
        let names = &self.index.file(fid).members;
        let diag = self.diag(
            codes::MODULE_UNKNOWN_MEMBER,
            span,
            format!("{module_name} has no member {member}"),
        );
        let listed = names.join(", ");
        self.suggest_member(
            diag,
            module_name,
            member,
            names.iter().map(String::as_str),
            &listed,
        )
    }
}
