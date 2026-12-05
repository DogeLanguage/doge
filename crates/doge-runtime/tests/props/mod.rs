//! Shared by the property tests. Values are built and read only through the
//! public surface the engines use (constructors, builtins, display), so the
//! properties hold whatever the internal representation is.

#![allow(dead_code)]

use doge_runtime::{DogeResult, Engine, Value};

/// An engine whose function calls run the closure, with no class: the
/// properties never reach a `show` or `equals` hook.
pub struct Calls<F>(pub F);

impl<F: FnMut(Value, Vec<Value>) -> DogeResult> Engine for Calls<F> {
    fn call(&mut self, callee: Value, args: Vec<Value>) -> DogeResult {
        (self.0)(callee, args)
    }

    fn inherits(&self, _: u32, _: u32) -> bool {
        false
    }

    fn has_method(&self, _: u32, _: &str) -> bool {
        false
    }
}

/// [`Calls`] for code that calls no function.
pub fn no_calls() -> Calls<fn(Value, Vec<Value>) -> DogeResult> {
    Calls(|_, _| Ok(Value::None))
}

/// `==` with no program running.
pub fn eq(a: &Value, b: &Value) -> DogeResult {
    doge_runtime::eq(a, b, &mut no_calls())
}

/// `str(value)` with no program running.
pub fn to_str(value: &Value) -> Value {
    doge_runtime::to_str(value, &mut no_calls()).expect("a number displays")
}

pub fn int(n: i64) -> Value {
    Value::int(n)
}

/// An Int of any size, read the way `int("…")` reads it.
pub fn big(digits: &str) -> Value {
    doge_runtime::to_int(&Value::str(digits), &Value::None).expect("an integer literal parses")
}

pub fn dec(text: &str) -> Value {
    doge_runtime::to_decimal(&Value::str(text)).expect("a decimal literal parses")
}

pub fn list_of_ints(items: &[i64]) -> Value {
    Value::list(items.iter().map(|item| int(*item)).collect())
}

/// What `bark` prints.
pub fn show(value: &Value) -> String {
    value.to_string()
}

/// One adapter per binary operator, so a change to the operator signatures is
/// a one-place fix here.
pub fn binop(op: fn(&Value, &Value) -> DogeResult, a: &Value, b: &Value) -> DogeResult {
    op(a, b)
}

/// `==` on values the generators build, none deep enough to reach the
/// recursion limit.
pub fn equal(a: &Value, b: &Value) -> bool {
    doge_runtime::try_values_equal(a, b, &mut no_calls()).expect("shallow values compare")
}

pub fn truthy(result: DogeResult) -> bool {
    result.expect("a comparison of numbers succeeds").truthy()
}

/// Failures are saved beside the test as `<test file>.regressions`, to be
/// committed so a found case is replayed first on every later run.
pub fn config() -> proptest::test_runner::Config {
    proptest::test_runner::Config {
        failure_persistence: Some(Box::new(
            proptest::test_runner::FileFailurePersistence::WithSource("regressions"),
        )),
        ..proptest::test_runner::Config::default()
    }
}
