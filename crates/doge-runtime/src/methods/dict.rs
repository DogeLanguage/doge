use super::BuiltinMethod;
use crate::args::{needs, take, take_opt};
use crate::error::{DogeError, DogeResult};
use crate::ordered_map::OrderedMap;
use crate::report::{warn_deprecated, Deprecation};
use crate::value::{Key, Shared, Value};

/// Kept in step with the `match` below by a unit test.
pub(super) const DICT_METHODS: &[BuiltinMethod] = methods![
    keys(),
    values(),
    items(),
    has(key),
    get(key; default),
    pop(key; default),
    remove(key),
    copy(),
    update(other),
    clear(),
];

pub(super) const DICT_REMOVE: Deprecation = Deprecation {
    code: "W0801",
    message: "Dict.remove is deprecated and will be removed in a future release",
    fix: "write d.pop(key), which removes the key and returns its value the same way",
};

pub(super) fn dict_method(
    entries: &Shared<OrderedMap>,
    name: &str,
    args: Vec<Value>,
) -> DogeResult {
    match name {
        "keys" => {
            let [] = take("Dict", name, args)?;
            Ok(Value::list(
                entries.borrow().keys().map(Key::to_value).collect(),
            ))
        }
        "values" => {
            let [] = take("Dict", name, args)?;
            let values = entries.borrow().iter().map(|(_, v)| v.clone()).collect();
            Ok(Value::list(values))
        }
        "items" => {
            let [] = take("Dict", name, args)?;
            let items = entries
                .borrow()
                .iter()
                .map(|(k, v)| Value::list(vec![k.to_value(), v.clone()]))
                .collect();
            Ok(Value::list(items))
        }
        "has" => {
            let [key] = take("Dict", name, args)?;
            Ok(Value::Bool(entries.borrow().contains_key(&Key::of(&key)?)))
        }
        "get" => {
            let ([key], default) = take_opt("Dict", name, args)?;
            let found = entries.borrow().get(&Key::of(&key)?).cloned();
            Ok(found.or(default).unwrap_or(Value::None))
        }
        "pop" => {
            let ([key], default) = take_opt("Dict", name, args)?;
            pop(entries, &key, default)
        }
        "remove" => {
            let [key] = take("Dict", name, args)?;
            warn_deprecated(&DICT_REMOVE);
            pop(entries, &key, None)
        }
        "copy" => {
            let [] = take("Dict", name, args)?;
            Ok(Value::dict(entries.borrow().clone()))
        }
        "update" => {
            let [other] = take("Dict", name, args)?;
            let Value::Dict(other) = &other else {
                return Err(needs("Dict.update", "a Dict", &other));
            };
            let incoming = other.borrow().clone();
            let mut entries = entries.borrow_mut();
            for (key, value) in incoming.iter() {
                entries.insert(key.clone(), value.clone());
            }
            Ok(Value::None)
        }
        "clear" => {
            let [] = take("Dict", name, args)?;
            entries.borrow_mut().clear();
            Ok(Value::None)
        }
        _ => Err(DogeError::attr_error(format!(
            "a Dict has no method {name}"
        ))),
    }
}

/// Without a default, an absent key is a catchable `KeyError`: removing what is
/// not there is a bug, not a query.
fn pop(entries: &Shared<OrderedMap>, key: &Value, default: Option<Value>) -> DogeResult {
    let key = Key::of(key)?;
    let removed = entries.borrow_mut().remove(&key);
    match (removed, default) {
        (Some(value), _) | (None, Some(value)) => Ok(value),
        (None, None) => Err(no_such_key(&key)),
    }
}

pub(crate) fn no_such_key(key: &Key) -> DogeError {
    DogeError::key_error(format!("no such key: {key}"))
}
