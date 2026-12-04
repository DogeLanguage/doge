//! `|`, `&`, `-`, and `^` on two Sets. Each builds a new Set, so `s |= t`
//! rebinds `s` like every augmented assignment. The result keeps the left Set's
//! order, then the right one's new elements.

use crate::error::{DogeError, DogeResult};
use crate::ordered_map::KeySet;
use crate::value::Value;

#[derive(Clone, Copy)]
pub(super) enum SetOp {
    Union,
    Intersection,
    Difference,
    SymmetricDifference,
}

impl SetOp {
    fn symbol(self) -> &'static str {
        match self {
            SetOp::Union => "|",
            SetOp::Intersection => "&",
            SetOp::Difference => "-",
            SetOp::SymmetricDifference => "^",
        }
    }
}

/// `None` when neither side is a Set, so the operator keeps its other meanings.
pub(super) fn set_binop(op: SetOp, a: &Value, b: &Value) -> Option<DogeResult> {
    match (a, b) {
        (Value::Set(x), Value::Set(y)) => {
            Some(Ok(Value::set(combine(op, &x.borrow(), &y.borrow()))))
        }
        (Value::Set(_), other) | (other, Value::Set(_)) => Some(Err(mixed(op, a, b, other))),
        _ => None,
    }
}

fn combine(op: SetOp, x: &KeySet, y: &KeySet) -> KeySet {
    let mut out = KeySet::new();
    let keep_left = |key| match op {
        SetOp::Union => true,
        SetOp::Intersection => y.contains_key(key),
        SetOp::Difference | SetOp::SymmetricDifference => !y.contains_key(key),
    };
    for key in x.keys().filter(|key| keep_left(key)) {
        out.insert(key.clone(), ());
    }
    if matches!(op, SetOp::Union | SetOp::SymmetricDifference) {
        for key in y.keys().filter(|key| !x.contains_key(key)) {
            out.insert(key.clone(), ());
        }
    }
    out
}

fn mixed(op: SetOp, a: &Value, b: &Value, other: &Value) -> DogeError {
    let sym = op.symbol();
    let err = DogeError::type_error(format!(
        "{sym} on Sets needs two Sets, got {} and {}",
        a.describe(),
        b.describe()
    ));
    match other {
        Value::List(_) | Value::Str(_) | Value::Dict(_) | Value::Bytes(_) => {
            let fixed = if matches!(a, Value::Set(_)) {
                format!("s {sym} set(xs)")
            } else {
                format!("set(xs) {sym} s")
            };
            err.with_hint(format!("convert the other side first: {fixed}"))
        }
        _ => err,
    }
}
