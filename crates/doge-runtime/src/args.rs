//! `label` everywhere names the callee as the user wrote it (`strings.split`,
//! `List.insert`).

use std::fmt::Display;
use std::time::Duration;

use bigdecimal::{FromPrimitive, ToPrimitive};
use num_bigint::BigInt;

use crate::display::{brief, brief_int};
use crate::error::{DogeError, DogeResult};
use crate::objects::method_arity_error;
use crate::value::{Int, Value};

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

/// Past the `i64` range is a `ValueError`.
pub(crate) fn int_arg(label: impl Display, v: &Value) -> DogeResult<i64> {
    index_arg(label, "an Int", v)
}

/// `expected` names the Int's role (`an Int index`) in the error wording.
pub(crate) fn index_arg(label: impl Display, expected: &str, v: &Value) -> DogeResult<i64> {
    match v {
        Value::Int(n) => n.to_i64().ok_or_else(|| {
            DogeError::value_error(format!(
                "{label} needs {expected}, but {} is too large",
                brief_int(n)
            ))
        }),
        _ => Err(needs(label, expected, v)),
    }
}

/// Where `index` falls among `len` items, counting from the end when negative.
/// With `end_ok`, `len` itself is a place too (inserting at the end). An Int
/// outside the items, however large, is an `IndexOutOfBounds`, as indexing is.
pub(crate) fn position_arg(
    label: impl Display,
    index: &Value,
    len: usize,
    end_ok: bool,
) -> DogeResult<usize> {
    let Value::Int(n) = index else {
        return Err(needs(label, "an Int index", index));
    };
    let places = if end_ok { len.saturating_add(1) } else { len };
    n.to_i64()
        .and_then(|i| {
            let from_start = if i < 0 {
                i.checked_add(i64::try_from(len).ok()?)?
            } else {
                i
            };
            usize::try_from(from_start).ok()
        })
        .filter(|&at| at < places)
        .ok_or_else(|| {
            DogeError::index_out_of_bounds(format!(
                "index {} is out of bounds for length {len}",
                brief_int(n)
            ))
        })
}

/// Where an `index_of` search over `len` items begins: 0 when `start` is
/// omitted, and a negative `start` counts from the end, stopping at 0. The
/// result may lie past `len`, where nothing is found, as it does for a start
/// past every machine Int.
pub(crate) fn search_start(
    label: impl Display,
    start: Option<&Value>,
    len: usize,
) -> DogeResult<usize> {
    let Some(start) = start else {
        return Ok(0);
    };
    let Value::Int(n) = start else {
        return Err(needs(label, "an Int start", start));
    };
    let magnitude = n
        .to_i64()
        .and_then(|n| usize::try_from(n.unsigned_abs()).ok())
        .unwrap_or(usize::MAX);
    Ok(if n.is_negative() {
        len.saturating_sub(magnitude)
    } else {
        magnitude
    })
}

/// How every message names the Float range: `{subject} is past the largest
/// Float (about 1.8e308)`.
pub(crate) fn past_largest_float(subject: impl Display) -> String {
    format!(
        "{subject} is past the largest Float (about {:.1e})",
        f64::MAX
    )
}

/// `converted` is `v.to_f64()` for an Int or Decimal `v`, which gives infinity
/// past the largest Float. An exact number is never infinite, so that is a
/// catchable `Overflow` instead.
pub(crate) fn finite_float(
    label: impl Display,
    v: &Value,
    converted: Option<f64>,
) -> DogeResult<f64> {
    converted.filter(|f| f.is_finite()).ok_or_else(|| {
        DogeError::overflow(format!(
            "{label} needs a number a Float can hold, but {}",
            past_largest_float(format_args!("this {}", v.type_name()))
        ))
    })
}

/// `f` truncated toward zero. NaN has no Int, a catchable `ValueError`; an
/// infinity is past every Int, an `Overflow`. A library member names itself in
/// the message (`nerd.floor cannot turn NaN into an Int`), `int()` does not.
pub(crate) fn float_to_int(label: Option<&dyn Display>, f: f64) -> DogeResult<Int> {
    if let Some(n) = BigInt::from_f64(f.trunc()) {
        return Ok(Int::from(n));
    }
    let who = label.map(|l| format!("{l} ")).unwrap_or_default();
    Err(if f.is_nan() {
        DogeError::value_error(format!("{who}cannot turn NaN into an Int"))
    } else {
        DogeError::overflow(format!(
            "{who}cannot turn {} into an Int: an Int is always finite",
            Value::Float(f)
        ))
    })
}

/// An Int past the largest Float is a catchable `Overflow`, never infinity.
pub(crate) fn number_arg(label: impl Display, v: &Value) -> DogeResult<f64> {
    match v {
        Value::Int(n) => finite_float(label, v, n.to_f64()),
        Value::Float(f) => Ok(*f),
        _ => Err(needs(label, "a number", v)),
    }
}

/// A negative, non-finite, or out-of-range count is a `ValueError`, never the
/// panic `Duration::from_secs_f64` would raise; an Int past the largest Float is
/// an `Overflow`, as in [`number_arg`].
pub(crate) fn seconds_arg(label: impl Display, v: &Value) -> DogeResult<Duration> {
    let secs = match v {
        Value::Int(n) => finite_float(&label, v, n.to_f64())?,
        Value::Float(f) => *f,
        _ => return Err(needs(label, "a number of seconds", v)),
    };
    if !secs.is_finite() || secs < 0.0 {
        return Err(DogeError::value_error(format!(
            "{label} cannot wait {} seconds: the duration must be finite and not negative",
            brief(v)
        )));
    }
    Duration::try_from_secs_f64(secs).map_err(|_| {
        DogeError::value_error(format!(
            "{label} cannot wait that long: the duration is out of range"
        ))
    })
}

/// Zero or negative is a `ValueError`.
pub(crate) fn byte_count(label: impl Display, v: &Value) -> DogeResult<usize> {
    let n = int_arg(&label, v)?;
    if n <= 0 {
        return Err(DogeError::value_error(format!(
            "{label} needs a positive byte count, got {n}"
        )));
    }
    Ok(usize::try_from(n).unwrap_or(usize::MAX))
}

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
    let extra = if argc > N { args.pop() } else { None };
    <[Value; N]>::try_from(args)
        .map(|required| (required, extra))
        .map_err(|_| method_arity_error(owner, method, N, Some(N.saturating_add(1)), argc))
}

/// `N` method arguments plus up to `K` optional trailing ones, in order.
pub(crate) fn take_opts<const N: usize, const K: usize>(
    owner: &str,
    method: &str,
    args: Vec<Value>,
) -> DogeResult<([Value; N], [Option<Value>; K])> {
    let argc = args.len();
    if argc < N || argc > N.saturating_add(K) {
        return Err(method_arity_error(
            owner,
            method,
            N,
            Some(N.saturating_add(K)),
            argc,
        ));
    }
    let mut args = args.into_iter();
    let required = std::array::from_fn(|_| args.next().unwrap_or(Value::None));
    Ok((required, std::array::from_fn(|_| args.next())))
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
    fn take_opts_fills_the_optional_ones_in_order() {
        let ([], [key, reverse]) = take_opts::<0, 2>("List", "sort", vec![Value::None]).unwrap();
        assert!(matches!((key, reverse), (Some(Value::None), None)));
        let err = take_opts::<0, 2>("List", "sort", vec![Value::None; 3]).unwrap_err();
        assert_eq!(err.message, "List.sort takes 0 to 2 arguments, got 3");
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

    #[test]
    fn an_int_past_the_largest_float_is_an_overflow_not_infinity() {
        let huge = Value::int(num_bigint::BigInt::from(10).pow(400));
        let err = number_arg("nap.stamp", &huge).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Overflow);
        assert_eq!(
            err.message,
            "nap.stamp needs a number a Float can hold, but this Int is past the largest Float (about 1.8e308)"
        );
        assert_eq!(
            seconds_arg("nap.rest", &huge).unwrap_err().kind,
            ErrorKind::Overflow
        );
        let big = Value::int(num_bigint::BigInt::from(10).pow(300));
        assert_eq!(number_arg("nap.stamp", &big).unwrap(), 1e300);
    }

    #[test]
    fn a_bad_duration_shows_the_seconds_as_bark_prints_them() {
        let err = seconds_arg("nap.rest", &Value::Float(-1e300)).unwrap_err();
        assert_eq!(
            err.message,
            "nap.rest cannot wait -1e300 seconds: the duration must be finite and not negative"
        );
    }
}
