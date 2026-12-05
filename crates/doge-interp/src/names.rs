//! Reading and writing a name where the resolver put it: a slot of the running
//! frame, or of its file's globals.

use doge_compiler as dc;
use std::collections::{HashMap, HashSet};

use doge_runtime::{add, add_assign, not_set, shown_operands, Cell, DogeResult, Value};

use crate::{cell, Ctx, Interp};

/// One global: unset until a binding runs, then a value, or a shared cell for
/// a name a top-level loop binds afresh for the functions defined in it.
#[derive(Clone, Default)]
pub(crate) enum Slot {
    #[default]
    Unset,
    Value(Value),
    Cell(Cell),
}

impl Slot {
    pub(crate) fn get(&self) -> Option<Value> {
        match self {
            Slot::Unset => None,
            Slot::Value(value) => Some(value.clone()),
            Slot::Cell(cell) => Some(cell.borrow().clone()),
        }
    }

    /// Reassign: into a cell the slot holds, which closures may share.
    pub(crate) fn set(&mut self, value: Value) {
        match self {
            Slot::Cell(cell) => *cell.borrow_mut() = value,
            other => *other = Slot::Value(value),
        }
    }

    /// The slot's cell, turning a value into one; none while unset.
    pub(crate) fn cell(&mut self) -> Option<Cell> {
        if let Slot::Value(value) = self {
            *self = Slot::Cell(cell(value.clone()));
        }
        match self {
            Slot::Cell(cell) => Some(cell.clone()),
            _ => None,
        }
    }
}

/// A home file's globals, in the slots the resolver numbered.
#[derive(Default)]
pub(crate) struct Globals {
    pub(crate) names: Vec<String>,
    by_name: HashMap<String, u32>,
    pub(crate) values: Vec<Slot>,
    /// Which slots hold a top-level loop's variable or a handler's error name,
    /// which no later code sees.
    scoped: Vec<bool>,
}

impl Globals {
    pub(crate) fn slot(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).map(|&slot| slot as usize)
    }

    pub(crate) fn get(&self, name: &str) -> Option<Value> {
        self.values.get(self.slot(name)?)?.get()
    }

    pub(crate) fn slot_mut(&mut self, name: &str) -> Option<&mut Slot> {
        let at = self.slot(name)?;
        self.values.get_mut(at)
    }

    pub(crate) fn is_bound(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Bound names later code sees, with their values, in slot order.
    pub(crate) fn bound(&self) -> impl Iterator<Item = (&String, Value)> + '_ {
        self.names
            .iter()
            .zip(&self.values)
            .zip(&self.scoped)
            .filter(|(_, scoped)| !**scoped)
            .filter_map(|((name, slot), _)| Some((name, slot.get()?)))
    }

    /// Take on the slots `globals` numbers beyond the ones here, unset, and the
    /// names it gives the ones here. A slot stays block-scoped only while each
    /// unit that binds it (`declared`) binds it as a loop variable or a caught
    /// error's name.
    pub(crate) fn extend(&mut self, globals: &[dc::GlobalSlot], declared: &HashSet<String>) {
        for (at, (name, global)) in self.names.iter_mut().zip(globals).enumerate() {
            if *name != global.name {
                if self.by_name.get(name.as_str()) == Some(&(at as u32)) {
                    self.by_name.remove(name.as_str());
                }
                self.by_name.insert(global.name.clone(), at as u32);
                name.clone_from(&global.name);
            }
        }
        for (scoped, global) in self.scoped.iter_mut().zip(globals) {
            if declared.contains(&global.name) {
                *scoped &= global.scoped;
            }
        }
        for global in globals.iter().skip(self.names.len()) {
            self.by_name
                .insert(global.name.clone(), self.names.len() as u32);
            self.names.push(global.name.clone());
            self.values.push(Slot::Unset);
            self.scoped.push(global.scoped);
        }
    }
}

impl Interp {
    /// The value in the slot `res` names, when it holds one.
    pub(crate) fn slot_value(&self, cx: Ctx, res: dc::Res) -> Option<Value> {
        match res {
            dc::Res::Local(at) => cx.frame.values.borrow().get(at as usize).cloned(),
            dc::Res::Cell(at) => cx
                .frame
                .cells
                .borrow()
                .get(at as usize)
                .map(|c| c.borrow().clone()),
            dc::Res::Global(at) | dc::Res::GlobalCell(at) | dc::Res::Function(at) => {
                self.globals(cx.fid).values.get(at as usize)?.get()
            }
            dc::Res::Builtin(_) | dc::Res::Class | dc::Res::Module | dc::Res::Unresolved => None,
        }
    }

    /// The value of the variable `name`, which the resolver bound to `res`: a
    /// global no binding has set yet is a catchable `NameError`.
    pub(crate) fn read_name(&self, cx: Ctx, name: &str, res: dc::Res) -> DogeResult<Value> {
        self.slot_value(cx, res).ok_or_else(|| not_set(name))
    }

    /// Store `value` in the slot `res` names, as `bind` says: a loop variable or
    /// caught error's cell is new each time, a global cell is new at each
    /// declaration, and a reassignment writes the current cell.
    pub(crate) fn bind(&mut self, cx: Ctx, (res, bind): (dc::Res, Bind), value: Value) {
        match (res, bind) {
            (dc::Res::Local(at), _) => {
                if let Some(slot) = cx.frame.values.borrow_mut().get_mut(at as usize) {
                    *slot = value;
                }
            }
            (dc::Res::Cell(at), Bind::Fresh) => {
                if let Some(slot) = cx.frame.cells.borrow_mut().get_mut(at as usize) {
                    *slot = cell(value);
                }
            }
            (dc::Res::Cell(at), _) => {
                if let Some(slot) = cx.frame.cells.borrow().get(at as usize) {
                    *slot.borrow_mut() = value;
                }
            }
            (dc::Res::GlobalCell(at), Bind::Declare | Bind::Fresh) => {
                if let Some(slot) = self.global_slot(cx, at) {
                    *slot = Slot::Cell(cell(value));
                }
            }
            (dc::Res::Global(at) | dc::Res::GlobalCell(at) | dc::Res::Function(at), _) => {
                if let Some(slot) = self.global_slot(cx, at) {
                    slot.set(value);
                }
            }
            (dc::Res::Builtin(_) | dc::Res::Class | dc::Res::Module | dc::Res::Unresolved, _) => {}
        }
    }

    /// Reassign the slot `res` names. The checker lets only a variable be
    /// written.
    pub(crate) fn store(&mut self, cx: Ctx, res: dc::Res, value: Value) {
        self.bind(cx, (res, Bind::Assign), value);
    }

    fn global_slot(&mut self, cx: Ctx, at: u32) -> Option<&mut Slot> {
        self.scope_of_mut(cx.fid)
            .globals
            .values
            .get_mut(at as usize)
    }

    /// The cell a global that a top-level loop binds afresh holds, for a
    /// function defined in that loop to capture.
    pub(crate) fn global_cell(&mut self, cx: Ctx, name: &str, at: u32) -> DogeResult<Cell> {
        self.global_slot(cx, at)
            .and_then(Slot::cell)
            .ok_or_else(|| not_set(name))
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
        let (old, tail) = shown_operands(old, tail.clone(), self)?;
        let tail = &tail;
        match res {
            dc::Res::Local(at) => {
                if let Some(slot) = cx.frame.values.borrow_mut().get_mut(at as usize) {
                    return add_assign(slot, old, tail);
                }
            }
            dc::Res::Cell(at) => {
                if let Some(cell) = cx.frame.cells.borrow().get(at as usize) {
                    return add_assign(&mut cell.borrow_mut(), old, tail);
                }
            }
            dc::Res::Global(at) => {
                if let Some(Slot::Value(slot)) = self.global_slot(cx, at) {
                    return add_assign(slot, old, tail);
                }
            }
            _ => {}
        }
        let updated = add(&old, tail, self)?;
        self.store(cx, res, updated);
        Ok(())
    }

    /// Give each cell a loop body declares a new one at the start of a pass,
    /// so a closure made in an earlier pass keeps its own.
    pub(crate) fn renew(&self, cx: Ctx, fresh: &[(String, dc::Res)]) {
        let mut cells = cx.frame.cells.borrow_mut();
        for (_, res) in fresh {
            if let dc::Res::Cell(at) = res {
                if let Some(slot) = cells.get_mut(*at as usize) {
                    *slot = cell(Value::None);
                }
            }
        }
    }
}

/// How a statement writes a name; see [`Interp::bind`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bind {
    Declare,
    Fresh,
    Assign,
}
