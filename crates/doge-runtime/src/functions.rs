use std::rc::Rc;

use crate::error::{DogeError, DogeResult};
use crate::value::{Cell, FunctionData, Value};

/// Read a captured cell, cloning the value out so the borrow ends here.
pub fn cell_get(cell: &Cell) -> Value {
    cell.borrow().clone()
}

/// Write a captured cell. Every writer shares the same cell, so the update is
/// visible to every closure that captured it.
pub fn cell_set(cell: &Cell, value: Value) {
    *cell.borrow_mut() = value;
}

/// Resolve a callee to the function it names. A class value calls the same way —
/// its `fn_id` is a constructor arm — so both unwrap to their shared
/// [`FunctionData`]. Calling anything else is a catchable `TypeError`, worded
/// from the caller's point of view.
pub fn callee_function(value: &Value) -> DogeResult<Rc<FunctionData>> {
    match value {
        Value::Function(f) | Value::Class(f) => Ok(Rc::clone(f)),
        other => Err(DogeError::type_error(format!(
            "cannot call {}: it is not a function",
            other.describe()
        ))),
    }
}

/// The "takes … arguments, got N" phrase shared by the function- and
/// method-arity errors: `2 arguments` when exact, `1 or 2 arguments` when one is
/// optional, `1 to 3 arguments` for a wider range, and `at least 1 argument` for a
/// variadic header (`max` is `None`). The compiler's `arity_phrase` reads the same
/// (guard `arity_wording_parity`).
pub(crate) fn arity_phrase(subject: &str, min: usize, max: Option<usize>, got: usize) -> String {
    let noun = |count: usize| if count == 1 { "argument" } else { "arguments" };
    let accepts = match max {
        Some(max) if max == min => format!("{min} {}", noun(min)),
        Some(max) if max == min + 1 => format!("{min} or {max} arguments"),
        Some(max) => format!("{min} to {max} arguments"),
        None => format!("at least {min} {}", noun(min)),
    };
    format!("{subject} takes {accepts}, got {got}")
}

/// The error an indirect call raises when the argument count is wrong, worded
/// like the compiler's user-function arity message. `max` is `None` when the
/// function is variadic.
pub fn function_arity_error(name: &str, min: usize, max: Option<usize>, got: usize) -> DogeError {
    DogeError::type_error(arity_phrase(name, min, max, got))
}

/// Bind a compiled call through a value (a function value, method, or class) to
/// its header: `required` parameters, then one optional parameter per entry of `defaults`,
/// then a variadic when `variadic`. A count out of range is the arity error; an
/// optional parameter no argument reached gets its default, evaluated only then
/// and fresh each call; surplus arguments become the variadic's List. Returns one
/// value per binding slot.
pub fn bind_positional<const N: usize>(
    label: &str,
    mut args: Vec<Value>,
    required: usize,
    defaults: &[fn() -> DogeResult<Value>],
    variadic: bool,
) -> DogeResult<[Value; N]> {
    let named = required + defaults.len();
    let max = (!variadic).then_some(named);
    let got = args.len();
    if got < required || max.is_some_and(|max| got > max) {
        return Err(function_arity_error(label, required, max, got));
    }
    let rest = args.split_off(got.min(named));
    for default in &defaults[args.len() - required..] {
        args.push(default()?);
    }
    if variadic {
        args.push(Value::list(rest));
    }
    Ok(<[Value; N]>::try_from(args)
        .expect("compiler bug: a dispatcher arm destructures a different slot count"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn cell_round_trips_and_shares() {
        let cell: Cell = Rc::new(std::cell::RefCell::new(Value::int(1)));
        assert!(crate::values_equal(&cell_get(&cell), &Value::int(1)));
        let shared = Rc::clone(&cell);
        cell_set(&cell, Value::int(2));
        // The write is visible through the shared handle.
        assert!(crate::values_equal(&cell_get(&shared), &Value::int(2)));
    }

    #[test]
    fn callee_function_unwraps_a_function() {
        let f = Value::function(3, "greet", vec![]);
        let got = callee_function(&f).expect("a function");
        assert_eq!(got.fn_id, 3);
    }

    #[test]
    fn calling_a_non_function_is_a_catchable_type_error() {
        let err = callee_function(&Value::int(1)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(err.message, "cannot call an Int: it is not a function");
    }

    #[test]
    fn function_arity_error_matches_the_user_wording() {
        assert_eq!(
            function_arity_error("greet", 2, Some(2), 1).message,
            "greet takes 2 arguments, got 1"
        );
        assert_eq!(
            function_arity_error("f", 1, Some(1), 0).message,
            "f takes 1 argument, got 0"
        );
    }

    fn texts<const N: usize>(values: [Value; N]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn bind_positional_fills_defaults_only_for_missing_slots() {
        fn mood() -> DogeResult<Value> {
            Ok(Value::str("happy"))
        }
        fn broken() -> DogeResult<Value> {
            Err(DogeError::type_error("default evaluated"))
        }
        let bound: [Value; 2] =
            bind_positional("greet", vec![Value::str("kabosu")], 1, &[mood], false).unwrap();
        assert_eq!(texts(bound), ["kabosu", "happy"]);
        let args = vec![Value::str("kabosu"), Value::str("sleepy")];
        let bound: [Value; 2] = bind_positional("greet", args, 1, &[broken], false).unwrap();
        assert_eq!(texts(bound), ["kabosu", "sleepy"]);
        let err = bind_positional::<2>("greet", vec![Value::int(1)], 1, &[broken], false);
        assert_eq!(err.unwrap_err().message, "default evaluated");
    }

    #[test]
    fn bind_positional_packs_the_variadic() {
        fn step() -> DogeResult<Value> {
            Ok(Value::int(1))
        }
        let args = (1..=4).map(Value::int).collect();
        let bound: [Value; 3] = bind_positional("tally", args, 1, &[step], true).unwrap();
        assert_eq!(texts(bound), ["1", "2", "[3, 4]"]);
        let bound: [Value; 3] =
            bind_positional("tally", vec![Value::int(7)], 1, &[step], true).unwrap();
        assert_eq!(texts(bound), ["7", "1", "[]"]);
    }

    #[test]
    fn bind_positional_reports_the_arity_error() {
        let too_few = bind_positional::<1>("party", Vec::new(), 1, &[], true).unwrap_err();
        assert_eq!(too_few.kind, ErrorKind::TypeError);
        assert_eq!(too_few.message, "party takes at least 1 argument, got 0");
        let args = vec![Value::None, Value::None, Value::None];
        let too_many = bind_positional::<2>("A.go", args, 1, &[|| Ok(Value::None)], false);
        assert_eq!(
            too_many.unwrap_err().message,
            "A.go takes 1 or 2 arguments, got 3"
        );
    }

    #[test]
    fn function_arity_error_reports_ranges_and_variadics() {
        assert_eq!(
            function_arity_error("greet", 1, Some(3), 4).message,
            "greet takes 1 to 3 arguments, got 4"
        );
        assert_eq!(
            function_arity_error("greet", 1, Some(2), 0).message,
            "greet takes 1 or 2 arguments, got 0"
        );
        assert_eq!(
            function_arity_error("party", 1, None, 0).message,
            "party takes at least 1 argument, got 0"
        );
    }
}
