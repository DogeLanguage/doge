//! The shared, mutable cell behind every List, Dict, and object. Freeing one
//! never recurses: the last handle to go moves the values it held onto a work
//! list and frees them in a loop, so a structure nested a million deep frees
//! without exhausting the native stack.

use std::cell::RefCell;
use std::ops::Deref;
use std::rc::Rc;

use super::Value;

/// What a shared cell holds and can hand over when it is freed.
pub trait Contents {
    /// Moves every value out into `out`, leaving `self` empty.
    fn drain_into(&mut self, out: &mut Vec<Value>);
}

impl Contents for Vec<Value> {
    fn drain_into(&mut self, out: &mut Vec<Value>) {
        if out.is_empty() {
            std::mem::swap(out, self);
        } else {
            out.append(self);
        }
    }
}

pub struct Shared<T: Contents>(Rc<RefCell<T>>);

impl<T: Contents> Shared<T> {
    pub fn new(contents: T) -> Shared<T> {
        Shared(Rc::new(RefCell::new(contents)))
    }

    /// The contents, when no other handle shares them.
    pub fn get_mut(&mut self) -> Option<&mut T> {
        Rc::get_mut(&mut self.0).map(RefCell::get_mut)
    }

    fn drain_if_last(&self, out: &mut Vec<Value>) {
        if Rc::strong_count(&self.0) == 1 {
            if let Ok(mut contents) = self.0.try_borrow_mut() {
                contents.drain_into(out);
            }
        }
    }
}

impl<T: Contents> Deref for Shared<T> {
    type Target = Rc<RefCell<T>>;

    fn deref(&self) -> &Rc<RefCell<T>> {
        &self.0
    }
}

impl<T: Contents> Clone for Shared<T> {
    fn clone(&self) -> Shared<T> {
        Shared(Rc::clone(&self.0))
    }
}

impl<T: Contents> Drop for Shared<T> {
    fn drop(&mut self) {
        let mut pending = Vec::new();
        self.drain_if_last(&mut pending);
        while let Some(value) = pending.pop() {
            match &value {
                Value::List(items) => items.drain_if_last(&mut pending),
                Value::Dict(entries) => entries.drain_if_last(&mut pending),
                Value::Object(object) => object.drain_if_last(&mut pending),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freeing_a_very_deep_structure_does_not_recurse() {
        let depth = 1_000_000;
        let mut value = Value::list(Vec::new());
        for i in 0..depth {
            value = if i % 2 == 0 {
                Value::list(vec![value])
            } else {
                let mut map = crate::ordered_map::OrderedMap::new();
                map.insert("next", value);
                Value::dict(map)
            };
        }
        let object = Value::object(0, "Node");
        crate::attr_set(&object, "next", value).unwrap();
        drop(object);
    }

    #[test]
    fn shared_contents_survive_while_another_handle_lives() {
        let inner = Value::list(vec![Value::int(1)]);
        let outer = Value::list(vec![inner.clone()]);
        drop(outer);
        assert_eq!(inner.to_string(), "[1]");
    }
}
