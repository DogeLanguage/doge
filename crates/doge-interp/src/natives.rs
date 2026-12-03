//! Registration of the runtime natives: the always-in-scope builtins and the
//! stdlib module functions, each named and sized by the compiler's `BUILTINS` and
//! `MODULES` tables and called through the runtime's `natives` registry.

use std::rc::Rc;

use doge_compiler as dc;
use doge_runtime::natives as rt_natives;
use doge_runtime::{DogeError, DogeResult, Value};

use crate::{Callable, Interp, Native};

impl Interp {
    /// Register every builtin and stdlib module function as a native callable with
    /// a stable `fn_id`, so it can be called directly or used as a function value.
    pub(crate) fn register_natives(&mut self) {
        for builtin in dc::BUILTINS {
            let id = self.push_native(
                builtin.name.to_string(),
                builtin.runtime_fn,
                builtin.arity_range(),
            );
            self.builtin_ids.insert(builtin.name.to_string(), id);
        }
        for module in dc::MODULES {
            for func in module.funcs {
                let name = format!("{}.{}", module.name, func.name);
                let id = self.push_native(name, func.runtime_fn, func.arity_range());
                self.module_fn_ids
                    .insert((module.name.to_string(), func.name.to_string()), id);
            }
        }
    }

    fn push_native(
        &mut self,
        name: String,
        runtime_fn: &'static str,
        arity: (usize, usize),
    ) -> usize {
        self.callables.push(Rc::new(Callable::Native(Native {
            name,
            runtime_fn,
            arity,
            wrapper: rt_natives::native(runtime_fn),
        })));
        self.callables.len() - 1
    }
}

/// Invoke a native the way a compiled function value does: one runtime
/// `call_native` that checks the arity and calls the wrapper.
pub(crate) fn call_native(native: &Native, args: Vec<Value>) -> DogeResult<Value> {
    let wrapper = native.wrapper.ok_or_else(|| {
        DogeError::type_error(format!(
            "interp bug: {} has no runtime native",
            native.runtime_fn
        ))
    })?;
    let (min, max) = native.arity;
    doge_runtime::call_native(&native.name, min, max, &args, wrapper)
}

/// The value of a stdlib module constant (`nerd.pi`), if `member` names one.
pub(crate) fn module_const(module: &dc::Module, member: &str) -> Option<Value> {
    module.const_fn(member).and_then(rt_natives::module_const)
}
