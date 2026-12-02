//! Built-in method dispatch for collection values — the counterpart of
//! [`crate::objects`] for `many` instances. A method call on a non-`Object`
//! receiver (`xs.append(1)`, `d.keys()`) routes here; the generated `call_method`
//! dispatcher handles `Object` receivers itself and forwards everything else.
//!
//! Behaviour lives here, not in codegen (generated Rust is thin glue): each
//! method mutates or reads the value's shared cell and returns a `Value`, and
//! every failure is a catchable [`DogeError`], never a panic.

use std::rc::Rc;

use bigdecimal::ToPrimitive;

use crate::error::{DogeError, DogeResult};
use crate::objects::method_arity_error;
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

/// The arity gate every method runs first: reuses the object-method wording so a
/// List/Dict arity error reads exactly like `Shibe.speak takes 1 argument, got 0`.
pub(super) fn check_arity(
    class: &str,
    method: &str,
    expected: usize,
    got: usize,
) -> DogeResult<()> {
    if got == expected {
        Ok(())
    } else {
        Err(method_arity_error(
            class,
            method,
            expected,
            Some(expected),
            got,
        ))
    }
}

/// Take an argument that must be an Int, or raise the standard type error naming
/// the method and what it got. `what` is the argument's role, e.g. `List.insert
/// needs an Int index`.
pub(super) fn expect_int(value: Value, what: &str) -> DogeResult<i64> {
    match value {
        // The argument is a machine index/count; a value past the i64 range can
        // never be a valid one, so it is a catchable error rather than a panic.
        Value::Int(n) => n
            .to_i64()
            .ok_or_else(|| DogeError::value_error(format!("{what}, but {n} is too large"))),
        other => Err(DogeError::type_error(format!(
            "{what}, got {}",
            other.describe()
        ))),
    }
}

/// Take an argument that must be a Str, or raise the standard type error naming
/// the method and what it got.
pub(super) fn expect_str(value: Value, what: &str) -> DogeResult<Rc<str>> {
    match value {
        Value::Str(s) => Ok(s),
        other => Err(DogeError::type_error(format!(
            "{what}, got {}",
            other.describe()
        ))),
    }
}

/// Take an argument that must be a Bytes, or raise the standard type error
/// naming the method and what it got.
pub(super) fn expect_bytes(value: Value, what: &str) -> DogeResult<Rc<[u8]>> {
    match value {
        Value::Bytes(b) => Ok(b),
        other => Err(DogeError::type_error(format!(
            "{what}, got {}",
            other.describe()
        ))),
    }
}
