use super::sort::sort_list;
use crate::args::{index_arg, take, take_opt};
use crate::error::{DogeError, DogeResult};
use crate::ops::{slice_contains, values_equal};
use crate::value::Value;

/// Every method name [`list_method`] dispatches, for the bound-method gate
/// (`has_builtin_method`). Kept in step with the `match` below by a unit test.
pub(super) const LIST_METHODS: &[&str] = &[
    "append", "pop", "insert", "remove", "index_of", "contains", "sort", "reverse", "clear",
];

pub(super) fn list_method(
    recv: &Value,
    name: &str,
    args: Vec<Value>,
    call: &mut dyn FnMut(Value, Vec<Value>) -> DogeResult,
) -> DogeResult {
    let Value::List(items) = recv else {
        unreachable!("compiler bug: list_method called on a non-List")
    };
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
            let idx = if i < 0 { i + len } else { i };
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
            let pos = items
                .borrow()
                .iter()
                .position(|element| values_equal(element, &target));
            match pos {
                Some(p) => {
                    items.borrow_mut().remove(p);
                    Ok(Value::None)
                }
                None => Err(DogeError::value_error("List.remove: item not found")),
            }
        }
        "index_of" => {
            let [target] = take("List", name, args)?;
            let pos = items
                .borrow()
                .iter()
                .position(|element| values_equal(element, &target));
            match pos {
                Some(p) => Ok(Value::int(p)),
                None => Err(DogeError::value_error("List.index_of: item not found")),
            }
        }
        "contains" => {
            let [target] = take("List", name, args)?;
            Ok(Value::Bool(slice_contains(&items.borrow(), &target)))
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
