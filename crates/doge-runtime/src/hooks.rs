//! The two methods doge calls on an object by name: `show`, which decides how it
//! displays, and `equals`, which decides `==`.

use crate::error::{DogeError, DogeResult};
use crate::functions::Engine;
use crate::value::Value;

/// The display hook's name.
pub const SHOW: &str = "show";

/// The equality hook's name.
pub const EQUALS: &str = "equals";

/// The engine a compiled program passes where only a hook could need one, when
/// no class of the program defines `show` or `equals`: no hook ever runs.
pub struct NoHooks;

impl Engine for NoHooks {
    fn call(&mut self, _: Value, _: Vec<Value>) -> DogeResult {
        Err(DogeError::type_error(
            "compiler bug: a hook ran in a program whose classes define none",
        ))
    }

    fn inherits(&self, _: u32, _: u32) -> bool {
        false
    }

    fn has_method(&self, _: u32, _: &str) -> bool {
        false
    }
}

/// `value`'s class and its hook `name`, when `value` is an object whose class
/// (or an ancestor) defines it.
fn hooked(value: &Value, name: &str, engine: &dyn Engine) -> Option<String> {
    let Value::Object(object) = value else {
        return None;
    };
    let data = object.borrow();
    engine
        .has_method(data.class_id, name)
        .then(|| data.class_name.to_string())
}

/// The text `value`'s `show` returns, when it is an object with one. A result
/// other than a Str is a catchable `TypeError`.
pub(crate) fn shown(value: &Value, engine: &mut dyn Engine) -> Option<DogeResult<String>> {
    let class = hooked(value, SHOW, engine)?;
    let text = engine.call(Value::bound_method(value.clone(), SHOW), Vec::new());
    Some(text.and_then(|text| match text {
        Value::Str(text) => Ok(text.to_string()),
        other => Err(DogeError::type_error(format!(
            "{class}.show must return a Str, got {}",
            other.describe()
        ))),
    }))
}

/// `a == b` through an `equals` hook: `a`'s when it is an object with one, else
/// `b`'s; `None` when neither has one. A result other than a Bool is a catchable
/// `TypeError`.
pub(crate) fn hooked_equal(
    a: &Value,
    b: &Value,
    engine: &mut dyn Engine,
) -> Option<DogeResult<bool>> {
    let (owner, other, class) = match hooked(a, EQUALS, engine) {
        Some(class) => (a, b, class),
        None => (b, a, hooked(b, EQUALS, engine)?),
    };
    let method = Value::bound_method(owner.clone(), EQUALS);
    let equal = engine.call(method, vec![other.clone()]);
    Some(equal.and_then(|equal| match equal {
        Value::Bool(equal) => Ok(equal),
        other => Err(DogeError::type_error(format!(
            "{class}.equals must return a Bool, got {}",
            other.describe()
        ))),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::{display, try_values_equal};

    /// Class 1 shows as `P` and equals anything that is an Int 1; class 2's
    /// hooks return the wrong type.
    struct Hooks;

    impl Engine for Hooks {
        fn call(&mut self, callee: Value, args: Vec<Value>) -> DogeResult {
            let Value::BoundMethod(method) = callee else {
                return Err(DogeError::type_error("only hooks run here"));
            };
            let Value::Object(object) = &method.receiver else {
                return Err(DogeError::type_error("a hook runs on an object"));
            };
            let good = object.borrow().class_id == 1;
            Ok(match (&*method.method, good) {
                (SHOW, true) => Value::str("P"),
                (EQUALS, true) => {
                    Value::Bool(matches!(args.first(), Some(Value::Int(n)) if n.small() == Some(1)))
                }
                _ => Value::int(0),
            })
        }

        fn inherits(&self, _: u32, _: u32) -> bool {
            false
        }

        fn has_method(&self, class_id: u32, name: &str) -> bool {
            matches!(class_id, 1 | 2) && matches!(name, SHOW | EQUALS)
        }
    }

    #[test]
    fn show_decides_display_also_inside_collections() {
        let p = Value::object(1, "P1");
        let nested = Value::list(vec![p.clone(), Value::str("s"), Value::object(3, "Q")]);
        assert_eq!(display(&p, &mut Hooks).unwrap(), "P");
        assert_eq!(display(&nested, &mut Hooks).unwrap(), "[P, \"s\", <Q>]");
        let bad = display(&Value::list(vec![Value::object(2, "Bad")]), &mut Hooks).unwrap_err();
        assert_eq!(bad.kind, ErrorKind::TypeError);
        assert_eq!(bad.message, "Bad.show must return a Str, got an Int");
    }

    #[test]
    fn equals_decides_equality_from_either_side() {
        let p = Value::object(1, "P1");
        assert!(try_values_equal(&p, &Value::int(1), &mut Hooks).unwrap());
        assert!(try_values_equal(&Value::int(1), &p, &mut Hooks).unwrap());
        assert!(!try_values_equal(&p, &Value::int(2), &mut Hooks).unwrap());
        let lists = (
            Value::list(vec![p.clone()]),
            Value::list(vec![Value::int(1)]),
        );
        assert!(try_values_equal(&lists.0, &lists.1, &mut Hooks).unwrap());
        let bad = try_values_equal(&Value::object(2, "Bad"), &p, &mut Hooks).unwrap_err();
        assert_eq!(bad.message, "Bad.equals must return a Bool, got an Int");
    }
}
