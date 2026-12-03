//! Shared by the property tests. Values are built and read only through the
//! public surface the engines use (constructors, builtins, display), so the
//! properties hold whatever the internal representation is.

#![allow(dead_code)]

use doge_runtime::{DogeResult, Value};

pub fn int(n: i64) -> Value {
    Value::int(n)
}

/// An Int of any size, read the way `int("…")` reads it.
pub fn big(digits: &str) -> Value {
    doge_runtime::to_int(&Value::str(digits)).expect("an integer literal parses")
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
pub fn binop(op: fn(Value, Value) -> DogeResult, a: &Value, b: &Value) -> DogeResult {
    op(a.clone(), b.clone())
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
