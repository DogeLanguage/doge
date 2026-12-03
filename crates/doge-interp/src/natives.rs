use std::rc::Rc;

use doge_compiler as dc;
use doge_runtime::natives as rt_natives;
use doge_runtime::Value;

use crate::{Callable, Interp, Native, NativeTarget};

impl Interp {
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
        let target = match rt_natives::native(runtime_fn) {
            Some(wrapper) => NativeTarget::Runtime(wrapper),
            None if runtime_fn == dc::PACK_ZOOM_RUNTIME_FN => NativeTarget::PackZoom,
            None => {
                panic!("compiler bug: {runtime_fn} in the compiler tables has no runtime native")
            }
        };
        self.callables.push(Rc::new(Callable::Native(Native {
            name,
            arity,
            target,
        })));
        self.callables.len() - 1
    }
}

pub(crate) fn module_const(module: &dc::Module, member: &str) -> Option<Value> {
    module.const_fn(member).and_then(rt_natives::module_const)
}
