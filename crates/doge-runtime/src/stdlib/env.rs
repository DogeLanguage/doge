use std::sync::OnceLock;

use crate::error::{DogeError, DogeResult};
use crate::stdlib::os_str_arg;
use crate::value::Value;

/// Excludes the program name. Unset reads back as no arguments.
static SCRIPT_ARGS: OnceLock<Vec<String>> = OnceLock::new();

/// Called once at startup by the compiled `main` or the interpreter's file
/// runner. Any later call is ignored, so the arguments are fixed for the run.
pub fn set_script_args(args: Vec<String>) {
    let _ = SCRIPT_ARGS.set(args);
}

pub fn env_args() -> DogeResult {
    let args = SCRIPT_ARGS
        .get()
        .map(|args| args.iter().map(Value::str).collect())
        .unwrap_or_default();
    Ok(Value::list(args))
}

/// `none` when the variable is unset. A name no variable can have, or a value
/// that is not UTF-8 text, is a `ValueError` rather than a `none` that would read
/// as unset.
pub fn env_get(name: &Value) -> DogeResult {
    let name = os_str_arg("env.get", "the name", name)?;
    if name.is_empty() || name.contains('=') {
        return Err(DogeError::value_error(format!(
            "env.get needs a variable name that is not empty and has no =, got \"{name}\""
        )));
    }
    match std::env::var_os(name).map(|value| value.into_string()) {
        None => Ok(Value::None),
        Some(Ok(value)) => Ok(Value::str(value)),
        Some(Err(_)) => Err(DogeError::value_error(format!(
            "env.get: {name} is set, but its value is not valid UTF-8 text, so no Str can hold it"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_default_to_empty() {
        match env_args().unwrap() {
            Value::List(items) => assert!(items.borrow().is_empty()),
            _ => panic!("expected a list"),
        }
    }

    #[test]
    fn a_name_no_variable_can_have_is_a_value_error() {
        for bad in ["", "A=B", "A\0B"] {
            let err = env_get(&Value::str(bad)).unwrap_err();
            assert_eq!(err.kind, crate::error::ErrorKind::ValueError, "{bad:?}");
        }
    }

    #[test]
    fn get_of_an_unset_variable_is_none() {
        let unset = Value::str("DOGE_SURELY_UNSET_VARIABLE_KABOSU");
        assert!(matches!(env_get(&unset).unwrap(), Value::None));
    }
}
