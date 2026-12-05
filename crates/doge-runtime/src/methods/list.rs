use super::sort::sort_list;
use super::{found_at, join, BuiltinMethod};
use crate::args::{index_arg, needs, search_start, str_arg, take, take_opt, take_opts};
use crate::error::{DogeError, DogeResult};
use crate::functions::Engine;
use crate::ops::{iter_arg, position_from, position_of, try_values_equal};
use crate::value::{Shared, Value};

/// Kept in step with the `match` below by a unit test.
pub(super) const LIST_METHODS: &[BuiltinMethod] = methods![
    append(item),
    pop(; index),
    insert(index, item),
    remove(item),
    index_of(item; start),
    contains(item),
    sort(; key, reverse),
    reverse(),
    clear(),
    extend(items),
    copy(),
    count(item),
    join(; sep),
];

pub(super) fn list_method(
    items: &Shared<Vec<Value>>,
    name: &str,
    args: Vec<Value>,
    engine: &mut dyn Engine,
) -> DogeResult {
    match name {
        "append" => {
            let [item] = take("List", name, args)?;
            items.borrow_mut().push(item);
            Ok(Value::None)
        }
        "pop" => {
            let ([], index) = take_opt("List", name, args)?;
            pop(items, index)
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
            let snapshot = items.borrow().clone();
            let pos = position_of(&snapshot, &target, engine)?;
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
            let items = items.borrow().clone();
            let start = search_start("List.index_of", start.as_ref(), items.len())?;
            Ok(found_at(position_from(&items, &target, start, engine)?))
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
            let snapshot = items.borrow().clone();
            Ok(Value::Bool(
                position_of(&snapshot, &target, engine)?.is_some(),
            ))
        }
        "sort" => {
            let ([], [key, reverse]) = take_opts("List", name, args)?;
            let reverse = match reverse {
                None | Some(Value::Bool(false)) => false,
                Some(Value::Bool(true)) => true,
                Some(other) => return Err(needs("List.sort", "a Bool for reverse", &other)),
            };
            sort_list(
                items,
                key.filter(|k| !matches!(k, Value::None)),
                reverse,
                &mut |f, args| engine.call(f, args),
            )?;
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
        "extend" => {
            let [more] = take("List", name, args)?;
            let more = iter_arg("List.extend", more)?;
            items.borrow_mut().extend(more);
            Ok(Value::None)
        }
        "copy" => {
            let [] = take("List", name, args)?;
            Ok(Value::list(items.borrow().clone()))
        }
        "count" => {
            let [target] = take("List", name, args)?;
            let snapshot = items.borrow().clone();
            let mut count = 0usize;
            for element in &snapshot {
                if try_values_equal(element, &target, engine)? {
                    count = count.saturating_add(1);
                }
            }
            Ok(Value::int(count))
        }
        _ => Err(DogeError::attr_error(format!(
            "a List has no method {name}"
        ))),
    }
}

/// Negative `index` counts from the end; no index takes the last element.
fn pop(items: &Shared<Vec<Value>>, index: Option<Value>) -> DogeResult {
    let mut list = items.borrow_mut();
    if list.is_empty() {
        return Err(DogeError::index_out_of_bounds(
            "cannot pop from an empty List",
        ));
    }
    let len = list.len() as i64;
    let i = match &index {
        Some(index) => index_arg("List.pop", "an Int index", index)?,
        None => -1,
    };
    let at = if i < 0 { i.saturating_add(len) } else { i };
    if at < 0 || at >= len {
        return Err(DogeError::index_out_of_bounds(format!(
            "index {i} is out of bounds for length {len}"
        )));
    }
    Ok(list.remove(at as usize))
}
