use crate::args::{needs, take};
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

/// Every method name [`dict_method`] dispatches, for the bound-method gate
/// (`has_builtin_method`). Kept in step with the `match` below by a unit test.
pub(super) const DICT_METHODS: &[&str] = &["keys", "values", "items", "has", "remove", "clear"];

pub(super) fn dict_method(recv: &Value, name: &str, args: Vec<Value>) -> DogeResult {
    let Value::Dict(entries) = recv else {
        unreachable!("compiler bug: dict_method called on a non-Dict")
    };
    match name {
        "keys" => {
            let [] = take("Dict", name, args)?;
            let keys = entries
                .borrow()
                .iter()
                .map(|(k, _)| Value::str(k))
                .collect();
            Ok(Value::list(keys))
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
                .map(|(k, v)| Value::list(vec![Value::str(k), v.clone()]))
                .collect();
            Ok(Value::list(items))
        }
        "has" => {
            let [key] = take("Dict", name, args)?;
            let Value::Str(k) = &key else {
                return Err(needs("Dict.has", "a Str key", &key));
            };
            Ok(Value::Bool(entries.borrow().contains_key(k.as_ref())))
        }
        "remove" => {
            let [key] = take("Dict", name, args)?;
            let Value::Str(k) = &key else {
                return Err(needs("Dict.remove", "a Str key", &key));
            };
            entries
                .borrow_mut()
                .remove(k.as_ref())
                .ok_or_else(|| DogeError::key_error(format!("no such key: {k:?}")))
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
