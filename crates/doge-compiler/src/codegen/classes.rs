//! Class constants: binding them where their class is defined, reading them
//! through the class or an instance, and the tables an instance read consults.

use super::*;
use crate::ast::{class_const_decls, class_const_key};

impl Codegen {
    /// The class `obj` names statically: `Shibe`, or a module's `util.Shibe`.
    pub(super) fn class_ref<'e>(&self, obj: &Expr, emit: &Emit<'e>) -> Option<&'e Class> {
        match obj {
            Expr::Ident {
                name,
                res: Res::Class,
                ..
            } => emit.index.class_named(emit.file_id, name),
            Expr::Attr { obj, name, .. } => match emit.import(obj)? {
                Import::User(fid) => emit.index.class_in(fid, name),
                Import::Stdlib(_) => None,
            },
            _ => None,
        }
    }

    /// `Class.NAME`: the global of the class that defines the constant nearest.
    pub(super) fn class_const_read(
        &self,
        class: &Class,
        name: &str,
        span: Span,
        emit: &Emit,
    ) -> String {
        let owner = emit
            .index
            .resolve_const(class, name)
            .expect("compiler bug: the checker rejects an unknown class constant");
        let key = class_const_key(&owner.name, name);
        let read = format!(
            "global_get(&env.{}, \"{}\")",
            field_name(owner.file_id, &key),
            escape_str(&key)
        );
        self.fail(emit, read, span)
    }

    /// `obj.name` read where some class has a constant `name`: a field, then the
    /// constant of the object's class, then a bound method; a class value's
    /// constant.
    pub(super) fn member_read(&self, obj: &Expr, name: &str, span: Span, emit: &Emit) -> String {
        emit.uses_attr_read.set(true);
        emit.uses_class_consts.set(true);
        let name = escape_str(name);
        let call = format!(
            "attr_get_member({}, \"{name}\", &class_has_method, &ClassConsts {{ class_of: &|ctor| DISPATCH.class_of(ctor), read: &|id| class_const(&*env, id, \"{name}\") }})",
            self.operand(obj, emit, false)
        );
        self.fail(emit, call, span)
    }

    /// The statements a class definition runs: its constants, in order.
    pub(super) fn class_consts(
        &self,
        stmt: &Stmt,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        if let Stmt::ObjDef { name, consts, .. } = stmt {
            for decl in class_const_decls(name, consts) {
                self.stmt(&decl, level, emit, out);
            }
        }
    }

    /// `class_const`, every constant an instance of each class reads, and
    /// `class_has_const`, which an assignment to such a name consults.
    pub(super) fn class_const_tables(&self, emit: &Emit) -> String {
        if !emit.uses_class_consts.get() {
            return String::new();
        }
        let mut reads = String::new();
        let mut names = Vec::new();
        for class in &emit.index.classes {
            for (name, owner) in emit.index.effective_consts(class) {
                let key = class_const_key(&owner.name, name);
                let pattern = format!("({}u32, \"{}\")", class.id, escape_str(name));
                reads.push_str(&format!(
                    "        {pattern} => Some(global_get(&env.{}, \"{}\")),\n",
                    field_name(owner.file_id, &key),
                    escape_str(&key)
                ));
                names.push(pattern);
            }
        }
        let names = if names.is_empty() {
            "false".to_string()
        } else {
            format!("matches!((class_id, name), {})", names.join(" | "))
        };
        let mut out = format!(
            "\nfn class_const(env: &Env, class_id: u32, name: &str) -> Option<DogeResult<Value>> {{\n    match (class_id, name) {{\n{reads}        _ => None,\n    }}\n}}\n\nfn class_has_const(class_id: u32, name: &str) -> bool {{\n    {names}\n}}\n"
        );
        if emit.uses_member_call.get() {
            out.push_str(CALL_MEMBER);
        }
        out
    }
}

/// `recv.name(args)` where some class has a constant `name`: a class value's
/// constant is called through its value, anything else gets the method.
const CALL_MEMBER: &str = "
fn call_member(recv: Value, name: &str, args: impl Into<CallArgs>, env: &mut Env) -> DogeResult<Value> {
    let consts = ClassConsts { class_of: &|ctor| DISPATCH.class_of(ctor), read: &|id| class_const(&*env, id, name) };
    match consts.of_class(&recv) {
        Some(callee) => DISPATCH.call_value(callee?, args.into(), env),
        None => DISPATCH.call_method(recv, name, args.into(), env),
    }
}
";

/// Whether some class of the program has a constant `name`, so reading or
/// setting `obj.name` must consult the class tables.
pub(super) fn any_class_const(index: &ProgramIndex, name: &str) -> bool {
    index
        .classes
        .iter()
        .any(|class| class.consts.iter().any(|own| own == name))
}
