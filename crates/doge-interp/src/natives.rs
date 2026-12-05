use doge_compiler as dc;
use doge_runtime::natives as rt_natives;
use doge_runtime::{DogeResult, Engine, Value};

use crate::{Callable, Interp, Native, NativeTarget};

impl Interp {
    pub(crate) fn register_natives(&mut self) {
        for builtin in dc::BUILTINS {
            let id = self.push_native(
                builtin.name.to_string(),
                builtin.runtime_fn,
                builtin.signature(),
            );
            self.builtin_ids.push(id);
        }
        for module in dc::MODULES {
            for func in module.funcs {
                let name = format!("{}.{}", module.name, func.name);
                let id = self.push_native(name, func.runtime_fn, func.signature());
                self.module_fn_ids
                    .insert((module.name.to_string(), func.name.to_string()), id);
            }
        }
    }

    fn push_native(
        &mut self,
        name: String,
        runtime_fn: &'static str,
        signature: dc::NativeSignature,
    ) -> usize {
        let target = match (
            rt_natives::native(runtime_fn),
            rt_natives::engine_native(runtime_fn),
        ) {
            (Some(wrapper), _) => NativeTarget::Runtime(wrapper),
            (None, Some(wrapper)) => NativeTarget::Engine(wrapper),
            (None, None) if runtime_fn == dc::PACK_ZOOM_RUNTIME_FN => NativeTarget::PackZoom,
            (None, None) => unwired(runtime_fn),
        };
        self.add_callable(Callable::Native(Native {
            name,
            signature,
            target,
        }))
    }
}

/// The guard `natives` checks every runtime function the compiler tables name.
#[cold]
#[expect(
    clippy::panic,
    reason = "the compiler tables and the runtime natives are checked to agree, so a gap is a compiler bug"
)]
fn unwired(runtime_fn: &str) -> ! {
    panic!("compiler bug: {runtime_fn} in the compiler tables has no runtime native")
}

/// What a builtin such as `sorted` or `isa` needs from the interpreter.
impl Engine for Interp {
    fn call(&mut self, callee: Value, args: Vec<Value>) -> DogeResult<Value> {
        self.call_value(callee, args, Vec::new())
    }

    fn has_method(&self, class_id: u32, name: &str) -> bool {
        self.method_of(class_id, name).is_some()
    }

    fn inherits(&self, class_id: u32, ctor: u32) -> bool {
        let mut class = Some(class_id);
        while let Some(data) = class.map(|id| self.class(id)) {
            if data.ctor_fn_id == ctor as usize {
                return true;
            }
            class = data.parent;
        }
        false
    }
}

pub(crate) fn module_const(module: &dc::Module, member: &str) -> Option<Value> {
    module.const_fn(member).and_then(rt_natives::module_const)
}
