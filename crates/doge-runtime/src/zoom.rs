//! Which globals `pack.zoom` copies into a pup: only those the pup's code can
//! reach. Each engine describes what every function and class names directly
//! (a [`ZoomTable`]); starting from the callee and its arguments, every function
//! value, class, or object met adds what its code names, and every global
//! reached is copied and searched in turn. A reachable global that cannot be
//! copied is a catchable error naming it. Code that takes values from another
//! thread (`pack.sniff`, `pack.fetch`) can meet any function or class, so it
//! also reaches every function's and class's globals; those are copied when
//! they can be and otherwise arrive as `none`, since nothing shows the pup uses
//! them.

use std::collections::HashSet;
use std::rc::Rc;

use crate::error::{DogeError, DogeResult};
use crate::pack::{pack_value, PackMode, Packed};
use crate::value::Value;

/// What one function's or class's code names directly: globals by index into
/// the engine's list, functions by id, classes by id. A class lists its
/// parent and everything its own methods name. `receives` marks code that takes
/// values from another thread.
#[derive(Clone, Copy, Default)]
pub struct Reach<'a> {
    pub globals: &'a [u32],
    pub functions: &'a [u32],
    pub classes: &'a [u32],
    pub receives: bool,
}

/// One engine's program, as `pack.zoom` sees it: each global's name (for
/// errors), and the [`Reach`] of every function id and class id.
pub struct ZoomTable<'a> {
    pub names: &'a [&'a str],
    pub functions: &'a [Reach<'a>],
    pub classes: &'a [Reach<'a>],
}

/// Every global in the engine's order, packed when reached; a global nothing
/// has set yet stays unset.
pub fn snapshot_globals(
    table: &ZoomTable,
    globals: &[Option<Value>],
    roots: &[&Value],
) -> DogeResult<Vec<Option<Packed>>> {
    let mut walk = Walk {
        table,
        globals,
        functions: vec![false; table.functions.len()],
        classes: vec![false; table.classes.len()],
        queue: Vec::new(),
        packed: globals.iter().map(|_| None).collect(),
        receives: false,
    };
    for root in roots {
        walk.search(root);
    }
    walk.follow(true)?;
    if walk.receives {
        for id in 0..table.functions.len() {
            walk.reach(Callable::Function, id);
        }
        for id in 0..table.classes.len() {
            walk.reach(Callable::Class, id);
        }
        walk.follow(false)?;
    }
    Ok(walk.packed)
}

#[derive(Clone, Copy)]
enum Callable {
    Function,
    Class,
}

struct Walk<'t, 'a> {
    table: &'t ZoomTable<'a>,
    globals: &'t [Option<Value>],
    functions: Vec<bool>,
    classes: Vec<bool>,
    /// Reached functions and classes whose [`Reach`] is not followed yet.
    queue: Vec<Reach<'a>>,
    packed: Vec<Option<Packed>>,
    receives: bool,
}

impl Walk<'_, '_> {
    fn reach(&mut self, kind: Callable, id: usize) {
        let (seen, reaches) = match kind {
            Callable::Function => (&mut self.functions, self.table.functions),
            Callable::Class => (&mut self.classes, self.table.classes),
        };
        if let (Some(seen @ false), Some(reach)) = (seen.get_mut(id), reaches.get(id)) {
            *seen = true;
            self.queue.push(*reach);
        }
    }

    /// Follows every reached function and class until nothing new is reached.
    /// A global reached on the way is copied, and with `strict` one that cannot
    /// be copied is an error.
    fn follow(&mut self, strict: bool) -> DogeResult<()> {
        while let Some(reach) = self.queue.pop() {
            self.receives |= reach.receives;
            for &id in reach.functions {
                self.reach(Callable::Function, id as usize);
            }
            for &id in reach.classes {
                self.reach(Callable::Class, id as usize);
            }
            for &at in reach.globals {
                self.global(at as usize, strict)?;
            }
        }
        Ok(())
    }

    fn global(&mut self, at: usize, strict: bool) -> DogeResult<()> {
        let Some(Some(value)) = self.globals.get(at) else {
            return Ok(());
        };
        if self.packed.get(at).is_some_and(Option::is_some) {
            return Ok(());
        }
        let packed = match pack_value(value, PackMode::Snapshot) {
            Ok(packed) => packed,
            Err(err) if strict => return Err(self.uncopyable(at, err)),
            Err(_) => Packed::None,
        };
        if let Some(slot) = self.packed.get_mut(at) {
            *slot = Some(packed);
        }
        self.search(value);
        Ok(())
    }

    fn uncopyable(&self, at: usize, err: DogeError) -> DogeError {
        let name = self.table.names.get(at).copied().unwrap_or("?");
        DogeError::new(
            err.kind,
            format!(
                "pack.zoom cannot copy the global {name} into the pup: {}",
                err.message
            ),
        )
        .with_hint(format!(
            "the pup's code reads {name}, so it must be copyable; pass what the pup needs as an argument instead"
        ))
    }

    /// Marks every function, class, and object class inside `value`.
    fn search(&mut self, value: &Value) {
        let mut stack = vec![value.clone()];
        let mut opened: HashSet<*const ()> = HashSet::new();
        while let Some(value) = stack.pop() {
            match &value {
                Value::Function(f) | Value::Class(f) => {
                    self.reach(Callable::Function, f.fn_id as usize);
                    if opened.insert(Rc::as_ptr(f).cast()) {
                        stack.extend(f.captures.iter().map(|cell| cell.borrow().clone()));
                    }
                }
                Value::Object(o) => {
                    if opened.insert(Rc::as_ptr(o).cast()) {
                        let o = o.borrow();
                        self.reach(Callable::Class, o.class_id as usize);
                        stack.extend(o.fields.values().cloned());
                    }
                }
                Value::List(items) => {
                    if opened.insert(Rc::as_ptr(items).cast()) {
                        stack.extend(items.borrow().iter().cloned());
                    }
                }
                Value::Dict(entries) => {
                    if opened.insert(Rc::as_ptr(entries).cast()) {
                        stack.extend(entries.borrow().iter().map(|(_, v)| v.clone()));
                    }
                }
                Value::BoundMethod(m) => stack.push(m.receiver.clone()),
                Value::Int(_)
                | Value::Float(_)
                | Value::Decimal(_)
                | Value::Str(_)
                | Value::Bytes(_)
                | Value::Bool(_)
                | Value::None
                | Value::Set(_)
                | Value::Range(_)
                | Value::Error(_)
                | Value::Socket(_)
                | Value::Pup(_)
                | Value::Bowl(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pup() -> Value {
        let (_, result) = std::sync::mpsc::channel();
        Value::pup(result)
    }

    /// Function 0 names global 0 and function 1; function 1 names global 1;
    /// function 2 receives from another thread and names global 2.
    fn copied(globals: &[Value], root: &Value) -> DogeResult<Vec<bool>> {
        let functions = [
            Reach {
                globals: &[0],
                functions: &[1],
                ..Reach::default()
            },
            Reach {
                globals: &[1],
                ..Reach::default()
            },
            Reach {
                globals: &[2],
                receives: true,
                ..Reach::default()
            },
        ];
        let table = ZoomTable {
            names: &["a", "b", "c", "d"],
            functions: &functions,
            classes: &[],
        };
        let globals: Vec<Option<Value>> = globals.iter().cloned().map(Some).collect();
        let packed = snapshot_globals(&table, &globals, &[root])?;
        Ok(packed.iter().map(Option::is_some).collect())
    }

    #[test]
    fn only_what_the_callee_names_is_copied() {
        let globals = [Value::int(1), Value::int(2), Value::int(3), pup()];
        let callee = Value::function(0, "f", vec![]);
        assert_eq!(
            copied(&globals, &callee).unwrap(),
            [true, true, false, false]
        );
    }

    #[test]
    fn a_function_inside_a_copied_global_is_followed() {
        let inner = Value::list(vec![Value::function(2, "g", vec![])]);
        let globals = [inner, Value::int(2), Value::int(3), Value::int(4)];
        let callee = Value::function(0, "f", vec![]);
        assert_eq!(
            copied(&globals, &callee).unwrap(),
            [true, true, true, false]
        );
    }

    #[test]
    fn a_reachable_pup_is_an_error_naming_the_global() {
        let globals = [pup(), Value::int(2), Value::int(3), Value::int(4)];
        let err = copied(&globals, &Value::function(0, "f", vec![])).unwrap_err();
        assert_eq!(
            err.message,
            "pack.zoom cannot copy the global a into the pup: cannot send a Pup to another pup"
        );
    }

    #[test]
    fn code_that_receives_copies_every_named_global_and_skips_a_pup() {
        let globals = [pup(), Value::int(2), Value::int(3), Value::int(4)];
        let callee = Value::function(2, "g", vec![]);
        assert_eq!(
            copied(&globals, &callee).unwrap(),
            [true, true, true, false]
        );
    }
}
