//! Class constants: bound where their class is defined, read through the class
//! or an instance.

use doge_compiler as dc;
use doge_runtime::{DogeResult, Value};

use crate::{Callable, Ctx, Interp, ModuleRef};

impl Interp {
    /// The class `obj` names statically: `Shibe`, or a module's `util.Shibe`.
    pub(crate) fn class_ref(&self, obj: &dc::Expr, cx: Ctx) -> Option<u32> {
        match obj {
            dc::Expr::Ident {
                name,
                res: dc::Res::Class,
                ..
            } => self.class_named(cx.fid, name),
            dc::Expr::Attr { obj, name, .. } => match self.module_base(obj, cx)? {
                (ModuleRef::User(fid), _) => self.class_id_in(fid, name),
                (ModuleRef::Stdlib(_), _) => None,
            },
            _ => None,
        }
    }

    /// The constant `name` an instance of class `class_id` reads: its own or the
    /// nearest ancestor's, `None` when no class of its chain has one.
    pub(crate) fn class_const(&self, class_id: u32, name: &str) -> Option<DogeResult<Value>> {
        let parent_of = |cid: u32| self.classes[cid as usize].parent;
        dc::walk_ancestry(class_id, parent_of, self.classes.len()).find_map(|cid| {
            let class = &self.classes[cid as usize];
            if !class.consts.iter().any(|own| own == name) {
                return None;
            }
            let key = dc::class_const_key(&class.name, name);
            Some(
                self.global(class.fid, &key)
                    .ok_or_else(|| doge_runtime::not_set(&key)),
            )
        })
    }

    /// The constant `name` a class value offers (`such c = Point`, then
    /// `c.ORIGIN`), `None` for any other value or a class without one.
    pub(crate) fn class_value_const(&self, recv: &Value, name: &str) -> Option<DogeResult<Value>> {
        let Value::Class(class) = recv else {
            return None;
        };
        self.class_const(self.class_of_ctor(class.fn_id)?, name)
    }

    /// The id of the class whose value carries the constructor `ctor`.
    pub(crate) fn class_of_ctor(&self, ctor: u32) -> Option<u32> {
        match self.callables.get(ctor as usize)?.as_ref() {
            Callable::Ctor(class_id) => Some(*class_id),
            _ => None,
        }
    }

    /// Bind the constants of the class `stmt` defines, in order.
    pub(crate) fn exec_class_consts(&mut self, stmt: &dc::Stmt, cx: Ctx) -> DogeResult<()> {
        if let dc::Stmt::ObjDef { name, consts, .. } = stmt {
            for decl in dc::class_const_decls(name, consts) {
                self.exec_stmt(&decl, cx)?;
            }
        }
        Ok(())
    }
}
