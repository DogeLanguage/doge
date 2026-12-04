use super::sort::sort_list;
use super::{found_at, join};
use crate::args::{index_arg, search_start, str_arg, take, take_opt};
use crate::error::{DogeError, DogeResult};
use crate::ops::{position_from, position_of};
use crate::value::{Shared, Value};

/// Kept in step with the `match` below by a unit test.
pub(super) const LIST_METHODS: &[&str] = &[
    "append", "pop", "insert", "remove", "index_of", "contains", "sort", "reverse", "clear", "join",
];

pub(super) fn list_method(
    items: &Shared<Vec<Value>>,
    name: &str,
    args: Vec<Value>,
    call: &mut dyn FnMut(Value, Vec<Value>) -> DogeResult,
) -> DogeResult {
    match name {
        "append" => {
            let [item] = take("List", name, args)?;
            items.borrow_mut().push(item);
            Ok(Value::None)
        }
        "pop" => {
            let [] = take("List", name, args)?;
            items
                .borrow_mut()
                .pop()
                .ok_or_else(|| DogeError::index_out_of_bounds("cannot pop from an empty List"))
        }
        "insert" => {
            let [index, item] = take("List", name, args)?;
            let i = index_arg("List.insert", "an Int index", &index)?;
            let mut list = items.borrow_mut();
            let len = list.len() as i64;
            let idx = if i < 0 { i.saturating_add(len) } else { i };
            if idx < 0 || idx > len {
                return Err(DogeError::index_out_of_bounds(format!(
                    "index {i} is out of bounds for length {len}"
                )));
            }
            list.insert(idx as usize, item);
            Ok(Value::None)
        }
        "remove" => {
            let [target] = take("List", name, args)?;
            let pos = position_of(&items.borrow(), &target)?;
            match pos {
                Some(p) => {
                    items.borrow_mut().remove(p);
                    Ok(Value::None)
                }
                None => Err(DogeError::value_error("List.remove: item not found")),
            }
        }
        "index_of" => {
            let ([target], start) = take_opt("List", name, args)?;
            let items = items.borrow();
            let start = search_start("List.index_of", start.as_ref(), items.len())?;
            Ok(found_at(position_from(&items, &target, start)?))
        }
        "join" => {
            let ([], sep) = take_opt("List", name, args)?;
            let sep = match &sep {
                Some(sep) => str_arg("List.join", sep)?,
                None => "",
            };
            join("List.join", &items.borrow(), sep)
        }
        "contains" => {
            let [target] = take("List", name, args)?;
            Ok(Value::Bool(
                position_of(&items.borrow(), &target)?.is_some(),
            ))
        }
        "sort" => {
            let ([], key) = take_opt("List", name, args)?;
            sort_list(items, key, call)?;
            Ok(Value::None)
        }
        "reverse" => {
            let [] = take("List", name, args)?;
            items.borrow_mut().reverse();
            Ok(Value::None)
        }
        "clear" => {
            let [] = take("List", name, args)?;
            items.borrow_mut().clear();
            Ok(Value::None)
        }
        _ => Err(DogeError::attr_error(format!(
            "a List has no method {name}"
        ))),
    }
}
