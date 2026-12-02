//! Built-in method dispatch for collection values — the counterpart of
//! [`crate::objects`] for `many` instances. A method call on a non-`Object`
//! receiver (`xs.append(1)`, `d.keys()`) routes here; the generated `call_method`
//! dispatcher handles `Object` receivers itself and forwards everything else.
//!
//! Behaviour lives here, not in codegen (generated Rust is thin glue): each
//! method mutates or reads the value's shared cell and returns a `Value`, and
//! every failure is a catchable [`DogeError`], never a panic.

use crate::error::DogeResult;
use crate::value::Value;

mod bytes;
mod dict;
mod list;
mod sort;
mod str;
#[cfg(test)]
mod tests;

use bytes::bytes_method;
use dict::dict_method;
use list::list_method;
use str::str_method;

/// Dispatch a method call on a List or Dict. `recv` is the receiver, `name` the
/// method, `args` the already-evaluated arguments. A non-collection receiver, an
/// unknown method, or a wrong argument count is a catchable error. `call` calls a
/// function value through the engine's own call path, which the runtime cannot
/// reach by itself — `List.sort` uses it to call its key function.
pub fn builtin_method(
    recv: &Value,
    name: &str,
    args: Vec<Value>,
    call: &mut dyn FnMut(Value, Vec<Value>) -> DogeResult,
) -> DogeResult {
    match recv {
        Value::List(_) => list_method(recv, name, args, call),
        Value::Dict(_) => dict_method(recv, name, args),
        Value::Bytes(_) => bytes_method(recv, name, args),
        Value::Str(_) => str_method(recv, name, args),
        // The dispatcher routes objects to its own class match, never here; this
        // defensive branch names the class rather than claiming "no methods".
        Value::Object(_) => Err(crate::objects::no_such_method(recv, name)),
        // No other value has methods at all. Listed by variant rather than a
        // wildcard, so a new Value variant with methods forces a decision here.
        Value::Int(_)
        | Value::Float(_)
        | Value::Decimal(_)
        | Value::Bool(_)
        | Value::None
        | Value::Function(_)
        | Value::Class(_)
        | Value::BoundMethod(_)
        | Value::Error(_)
        | Value::Socket(_)
        | Value::Pup(_)
        | Value::Bowl(_) => Err(crate::objects::no_methods_error(recv)),
    }
}

/// The built-in methods of every value type that has them, keyed by the type's
/// user-facing name. Each method-name set lives beside its type's dispatch, so
/// binding, dispatch, and the docs guard all read the same names.
pub const METHOD_TABLES: &[(&str, &[&str])] = &[
    ("List", list::LIST_METHODS),
    ("Dict", dict::DICT_METHODS),
    ("Bytes", bytes::BYTES_METHODS),
    ("Str", str::STR_METHODS),
];

/// Whether `recv`'s type has a built-in method named `name` (per [`METHOD_TABLES`]).
/// A bound method read (`such f = xs.append`) checks this before capturing the receiver.
pub fn has_builtin_method(recv: &Value, name: &str) -> bool {
    METHOD_TABLES
        .iter()
        .any(|(type_name, methods)| *type_name == recv.type_name() && methods.contains(&name))
}
