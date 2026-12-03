use std::sync::OnceLock;

use crate::args::str_arg;
use crate::error::DogeResult;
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

/// `none` when the variable is unset or not valid text.
pub fn env_get(name: &Value) -> DogeResult {
    let name = str_arg("env.get", name)?;
    match std::env::var(name) {
        Ok(value) => Ok(Value::str(value)),
        Err(_) => Ok(Value::None),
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
    fn get_of_an_unset_variable_is_none() {
        let unset = Value::str("DOGE_SURELY_UNSET_VARIABLE_KABOSU");
        assert!(matches!(env_get(&unset).unwrap(), Value::None));
    }
}
