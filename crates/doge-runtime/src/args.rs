//! Reading and validating the arguments of builtins, stdlib members, and
//! collection methods. Every argument type error reads
//! `{label} needs {expected}, got {a value}`, where `label` names the callee as
//! the user wrote it (`strings.split`, `List.insert`).

use std::fmt::Display;
use std::time::Duration;

use bigdecimal::ToPrimitive;

use crate::error::{DogeError, DogeResult};
use crate::objects::method_arity_error;
use crate::value::Value;

pub(crate) fn needs(label: impl Display, expected: impl Display, got: &Value) -> DogeError {
    DogeError::type_error(format!("{label} needs {expected}, got {}", got.describe()))
}

pub(crate) fn str_arg(label: impl Display, v: &Value) -> DogeResult<&str> {
    match v {
        Value::Str(s) => Ok(s),
        _ => Err(needs(label, "a Str", v)),
    }
}

pub(crate) fn bytes_arg(label: impl Display, v: &Value) -> DogeResult<&[u8]> {
    match v {
        Value::Bytes(b) => Ok(b),
        _ => Err(needs(label, "a Bytes", v)),
    }
}

/// An Int as `i64`; one past the `i64` range is a `ValueError`.
pub(crate) fn int_arg(label: impl Display, v: &Value) -> DogeResult<i64> {
    index_arg(label, "an Int", v)
}

/// An Int used as a position. `expected` names its role (`an Int index`), and
/// one past the `i64` range is a `ValueError` worded with that role.
pub(crate) fn index_arg(label: impl Display, expected: &str, v: &Value) -> DogeResult<i64> {
    match v {
        Value::Int(n) => n.to_i64().ok_or_else(|| {
            DogeError::value_error(format!("{label} needs {expected}, but {n} is too large"))
        }),
        _ => Err(needs(label, expected, v)),
    }
}

/// An Int or Float as `f64`; an Int too large for a Float is an `Overflow`.
pub(crate) fn number_arg(label: impl Display, v: &Value) -> DogeResult<f64> {
    match v {
        Value::Int(n) => n
            .to_f64()
            .ok_or_else(|| DogeError::overflow(format!("{n} is too large for {label}"))),
        Value::Float(f) => Ok(*f),
        _ => Err(needs(label, "a number", v)),
    }
}

/// Int or Float seconds as a `Duration`. A negative, non-finite, or
/// out-of-range count is a `ValueError`, never the panic
/// `Duration::from_secs_f64` would raise.
pub(crate) fn seconds_arg(label: impl Display, v: &Value) -> DogeResult<Duration> {
    let secs = match v {
        Value::Int(n) => n
            .to_f64()
            .ok_or_else(|| DogeError::overflow(format!("{n} is too large for {label}")))?,
        Value::Float(f) => *f,
        _ => return Err(needs(label, "a number of seconds", v)),
    };
    if !secs.is_finite() || secs < 0.0 {
        return Err(DogeError::value_error(format!(
            "{label} cannot wait {secs} seconds: the duration must be finite and not negative"
        )));
    }
    Duration::try_from_secs_f64(secs).map_err(|_| {
        DogeError::value_error(format!(
            "{label} cannot wait that long: the duration is out of range"
        ))
    })
}

/// A positive Int byte count; zero or negative is a `ValueError`.
pub(crate) fn byte_count(label: impl Display, v: &Value) -> DogeResult<usize> {
    let n = int_arg(&label, v)?;
    if n <= 0 {
        return Err(DogeError::value_error(format!(
            "{label} needs a positive byte count, got {n}"
        )));
    }
    Ok(usize::try_from(n).unwrap_or(usize::MAX))
}

/// Exactly `N` method arguments, or the arity error `{owner}.{method} takes …`.
pub(crate) fn take<const N: usize>(
    owner: &str,
    method: &str,
    args: Vec<Value>,
) -> DogeResult<[Value; N]> {
    <[Value; N]>::try_from(args)
        .map_err(|args| method_arity_error(owner, method, N, Some(N), args.len()))
}

/// `N` method arguments plus one optional trailing one.
pub(crate) fn take_opt<const N: usize>(
    owner: &str,
    method: &str,
    mut args: Vec<Value>,
) -> DogeResult<([Value; N], Option<Value>)> {
    let argc = args.len();
    let extra = if argc == N + 1 { args.pop() } else { None };
    <[Value; N]>::try_from(args)
        .map(|required| (required, extra))
        .map_err(|_| method_arity_error(owner, method, N, Some(N + 1), argc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn needs_names_the_callee_the_expectation_and_the_value() {
        let err = str_arg("strings.split", &Value::int(1)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(err.message, "strings.split needs a Str, got an Int");
    }

    #[test]
    fn take_returns_exactly_n_or_an_arity_error() {
        let [a, b] = take("List", "insert", vec![Value::int(1), Value::int(2)]).unwrap();
        assert!(matches!((a, b), (Value::Int(_), Value::Int(_))));
        let err = take::<2>("List", "insert", vec![Value::int(1)]).unwrap_err();
        assert_eq!(err.message, "List.insert takes 2 arguments, got 1");
    }

    #[test]
    fn take_opt_accepts_n_or_n_plus_one() {
        let ([_], extra) = take_opt::<1>("Bytes", "find", vec![Value::int(1)]).unwrap();
        assert!(extra.is_none());
        let ([_], extra) =
            take_opt::<1>("Bytes", "find", vec![Value::int(1), Value::int(2)]).unwrap();
        assert!(extra.is_some());
        let err = take_opt::<1>("Bytes", "find", vec![]).unwrap_err();
        assert_eq!(err.message, "Bytes.find takes 1 or 2 arguments, got 0");
    }

    #[test]
    fn a_too_large_int_names_what_was_needed() {
        let huge = Value::int(1u128 << 70);
        let err = int_arg("roll.seed", &huge).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(
            err.message,
            "roll.seed needs an Int, but 1180591620717411303424 is too large"
        );
        let err = index_arg("List.insert", "an Int index", &huge).unwrap_err();
        assert_eq!(
            err.message,
            "List.insert needs an Int index, but 1180591620717411303424 is too large"
        );
    }

    #[test]
    fn byte_count_rejects_zero_and_negative() {
        assert_eq!(byte_count("howl.recv", &Value::int(3)).unwrap(), 3);
        let err = byte_count("howl.recv", &Value::int(0)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(err.message, "howl.recv needs a positive byte count, got 0");
    }
}
