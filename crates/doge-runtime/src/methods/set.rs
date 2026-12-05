use super::BuiltinMethod;
use crate::args::{needs, take};
use crate::error::{DogeError, DogeResult};
use crate::ordered_map::KeySet;
use crate::value::{Key, Shared, Value};

/// Kept in step with the `match` below by a unit test.
pub(super) const SET_METHODS: &[BuiltinMethod] =
    methods![add(item), remove(item), clear(), copy(), is_subset(other),];

pub(super) fn set_method(elements: &Shared<KeySet>, name: &str, args: Vec<Value>) -> DogeResult {
    match name {
        "add" => {
            let [item] = take("Set", name, args)?;
            elements.borrow_mut().insert(Key::of(&item)?, ());
            Ok(Value::None)
        }
        "remove" => {
            let [item] = take("Set", name, args)?;
            let key = Key::of(&item)?;
            match elements.borrow_mut().remove(&key) {
                Some(()) => Ok(Value::None),
                None => Err(
                    DogeError::key_error(format!("the Set has no element {key}"))
                        .with_hint("check first with: if x in s"),
                ),
            }
        }
        "clear" => {
            let [] = take("Set", name, args)?;
            elements.borrow_mut().clear();
            Ok(Value::None)
        }
        "copy" => {
            let [] = take("Set", name, args)?;
            Ok(Value::set(elements.borrow().clone()))
        }
        "is_subset" => {
            let [other] = take("Set", name, args)?;
            let Value::Set(other) = &other else {
                return Err(needs("Set.is_subset", "a Set", &other));
            };
            let (mine, theirs) = (elements.borrow(), other.borrow());
            let subset = mine.keys().all(|key| theirs.contains_key(key));
            Ok(Value::Bool(subset))
        }
        _ => Err(DogeError::attr_error(format!("a Set has no method {name}"))),
    }
}
