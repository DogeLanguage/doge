//! Reading and writing a name where the resolver put it: a slot of the running
//! frame, or of its file's globals.

use doge_compiler as dc;
use doge_runtime::{add, add_assign, DogeError, DogeResult, Value};

use crate::{Ctx, Interp};

impl Interp {
    /// The value in the slot `res` names, when it holds one.
    pub(crate) fn slot_value(&self, cx: Ctx, res: dc::Res) -> Option<Value> {
        match res {
            dc::Res::Local(at) => cx.frame.values.borrow().get(at as usize).cloned(),
            dc::Res::Cell(at) => cx.frame.cells.get(at as usize).map(|c| c.borrow().clone()),
            dc::Res::Global(at) | dc::Res::Function(at) => {
                self.globals(cx.fid).values.get(at as usize)?.clone()
            }
            dc::Res::Builtin(_) | dc::Res::Class | dc::Res::Module | dc::Res::Unresolved => None,
        }
    }

    /// The value of the variable `name`, which the resolver bound to `res`.
    pub(crate) fn read_name(&self, cx: Ctx, name: &str, res: dc::Res) -> DogeResult<Value> {
        self.slot_value(cx, res)
            .ok_or_else(|| DogeError::type_error(format!("doge does not know the name {name}")))
    }

    /// Store `value` in the slot `res` names. The checker lets only a variable be
    /// written.
    pub(crate) fn store(&mut self, cx: Ctx, res: dc::Res, value: Value) {
        match res {
            dc::Res::Local(at) => {
                if let Some(slot) = cx.frame.values.borrow_mut().get_mut(at as usize) {
                    *slot = value;
                }
            }
            dc::Res::Cell(at) => {
                if let Some(cell) = cx.frame.cells.get(at as usize) {
                    *cell.borrow_mut() = value;
                }
            }
            dc::Res::Global(at) | dc::Res::Function(at) => {
                let globals = &mut self.scope_of_mut(cx.fid).globals;
                if let Some(slot) = globals.values.get_mut(at as usize) {
                    *slot = Some(value);
                }
            }
            dc::Res::Builtin(_) | dc::Res::Class | dc::Res::Module | dc::Res::Unresolved => {}
        }
    }

    /// `name += tail` (or `name = name + tail`) with `old`, the value the slot
    /// held when the statement read it: appends in place when nothing else
    /// shares it.
    pub(crate) fn append_to(
        &mut self,
        cx: Ctx,
        res: dc::Res,
        old: Value,
        tail: &Value,
    ) -> DogeResult<()> {
        match res {
            dc::Res::Local(at) => {
                if let Some(slot) = cx.frame.values.borrow_mut().get_mut(at as usize) {
                    return add_assign(slot, old, tail);
                }
            }
            dc::Res::Cell(at) => {
                if let Some(cell) = cx.frame.cells.get(at as usize) {
                    return add_assign(&mut cell.borrow_mut(), old, tail);
                }
            }
            dc::Res::Global(at) | dc::Res::Function(at) => {
                let globals = &mut self.scope_of_mut(cx.fid).globals;
                if let Some(Some(slot)) = globals.values.get_mut(at as usize) {
                    return add_assign(slot, old, tail);
                }
            }
            dc::Res::Builtin(_) | dc::Res::Class | dc::Res::Module | dc::Res::Unresolved => {}
        }
        let updated = add(&old, tail)?;
        self.store(cx, res, updated);
        Ok(())
    }
}
