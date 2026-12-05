//! A method call on a non-`Object` receiver (`xs.append(1)`, `d.keys()`) routes
//! here; [`crate::Dispatch`] runs `Object` receivers' methods itself.

use crate::error::DogeResult;
use crate::functions::Engine;
use crate::report::Deprecation;
use crate::value::Value;

mod bytes;
mod dict;
mod list;
mod set;
mod sort;
mod str;
#[cfg(test)]
mod tests;

use bytes::bytes_method;
use dict::dict_method;
pub(crate) use dict::no_such_key;
use list::list_method;
use set::set_method;
pub(crate) use sort::{extreme, list_order, sort_values};
use str::str_method;
pub(crate) use str::{char_index_of, join, replace, split};

/// A search's result: the position, or `none` when absent.
fn found_at(position: Option<usize>) -> Value {
    position.map_or(Value::None, Value::int)
}

/// `engine` calls a function value through the engine's own call path, which
/// the runtime cannot reach by itself: `List.sort` calls its key function, and
/// a search compares with an object's `equals`.
pub fn builtin_method(
    recv: &Value,
    name: &str,
    args: Vec<Value>,
    engine: &mut dyn Engine,
) -> DogeResult {
    match recv {
        Value::List(items) => list_method(items, name, args, engine),
        Value::Dict(entries) => dict_method(entries, name, args),
        Value::Set(elements) => set_method(elements, name, args),
        Value::Bytes(bytes) => bytes_method(bytes, name, args),
        Value::Str(text) => str_method(text, name, args),
        // Both engines route objects to their own class methods, never here; this
        // defensive branch names the class rather than claiming "no methods".
        Value::Object(_) => Err(crate::objects::no_such_method(recv, name)),
        // Listed by variant rather than a wildcard, so a new Value variant forces
        // a decision here.
        Value::Int(_)
        | Value::Float(_)
        | Value::Decimal(_)
        | Value::Bool(_)
        | Value::None
        | Value::Range(_)
        | Value::Function(_)
        | Value::Class(_)
        | Value::BoundMethod(_)
        | Value::Socket(_)
        | Value::Pup(_)
        | Value::Bowl(_) => Err(crate::objects::no_methods_error(recv)),
    }
}

/// Every runtime deprecation, so a guard can check each code is registered.
pub const DEPRECATIONS: &[&Deprecation] = &[&dict::DICT_REMOVE];

/// Keyed by the user-facing type name. Each name set lives beside its type's
/// dispatch, so binding, dispatch, and the docs guard all read the same names.
pub const METHOD_TABLES: &[(&str, &[&str])] = &[
    ("List", list::LIST_METHODS),
    ("Dict", dict::DICT_METHODS),
    ("Set", set::SET_METHODS),
    ("Bytes", bytes::BYTES_METHODS),
    ("Str", str::STR_METHODS),
];

pub fn has_builtin_method(recv: &Value, name: &str) -> bool {
    METHOD_TABLES
        .iter()
        .any(|(type_name, methods)| *type_name == recv.type_name() && methods.contains(&name))
}
