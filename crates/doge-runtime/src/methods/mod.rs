//! A method call on a non-`Object` receiver (`xs.append(1)`, `d.keys()`) routes
//! here; [`crate::Dispatch`] runs `Object` receivers' methods itself.

use crate::bind::{CallArgs, Signature};
use crate::error::DogeResult;
use crate::functions::Engine;
use crate::report::Deprecation;
use crate::value::Value;

/// One collection method: its parameters, the first `required` of them taken by
/// position only and the rest optional, by position or by name.
pub struct BuiltinMethod {
    pub name: &'static str,
    pub params: &'static [&'static str],
    pub required: usize,
}

impl BuiltinMethod {
    pub const fn signature(&self) -> Signature<'static> {
        Signature::native(self.params, self.required)
    }
}

const fn count(names: &[&str]) -> usize {
    names.len()
}

/// `methods![pop(; index), insert(index, item)]`: a parameter after `;` is
/// optional.
macro_rules! methods {
    ($($name:ident($($param:ident),* $(; $($opt:ident),*)?)),* $(,)?) => {
        &[$(BuiltinMethod {
            name: stringify!($name),
            params: &[$(stringify!($param),)* $($(stringify!($opt),)*)?],
            required: super::count(&[$(stringify!($param)),*]),
        }),*]
    };
}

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
    args: CallArgs,
    engine: &mut dyn Engine,
) -> DogeResult {
    let args = match method(recv, name) {
        Some(method) if !args.keywords.is_empty() => method
            .signature()
            .bind(&format!("{}.{name}", recv.type_name()), args)?
            .into_positional(),
        _ => args.positional,
    };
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

/// Keyed by the user-facing type name. Each table lives beside its type's
/// dispatch, so binding, dispatch, and the docs guard all read the same names.
pub const METHOD_TABLES: &[(&str, &[BuiltinMethod])] = &[
    ("List", list::LIST_METHODS),
    ("Dict", dict::DICT_METHODS),
    ("Set", set::SET_METHODS),
    ("Bytes", bytes::BYTES_METHODS),
    ("Str", str::STR_METHODS),
];

pub fn has_builtin_method(recv: &Value, name: &str) -> bool {
    method(recv, name).is_some()
}

fn method(recv: &Value, name: &str) -> Option<&'static BuiltinMethod> {
    let (_, methods) = METHOD_TABLES
        .iter()
        .find(|(type_name, _)| *type_name == recv.type_name())?;
    methods.iter().find(|method| method.name == name)
}
