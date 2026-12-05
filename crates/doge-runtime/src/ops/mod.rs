use bigdecimal::{BigDecimal, ToPrimitive};

use crate::value::Value;

mod arith;
mod bits;
mod compare;
mod decimal;
mod float;
mod index;
mod int;
mod sets;
mod size;
#[cfg(test)]
mod tests;

pub(crate) use arith::try_vec_with_capacity;
pub use arith::{add, add_assign, div, floordiv, mul, neg, not_, pow, rem, shown_operands, sub};
pub use bits::{bitand, bitnot, bitor, bitxor, shl, shr};
#[cfg(test)]
pub(crate) use compare::values_equal;
pub use compare::{eq, ge, gt, in_, le, lt, ne, not_in, try_values_equal};
pub(crate) use compare::{nested_too_deep, order, position_from, position_of, NESTING_LIMIT};
pub use index::{index_get, index_set, iter_value, slice_get, unpack_value, Walk};
pub(crate) use index::{iter_arg, walk_arg};
pub(crate) use size::{check_decimal_digits, check_int_bits, decimal_digits, decimal_text_bits};

/// `Decimal` is deliberately excluded: it is exact and never silently joins
/// inexact Float math.
pub(super) fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Int(n) => n.to_f64(),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

/// `Float` is excluded because it is inexact.
pub(super) fn as_decimal(v: &Value) -> Option<BigDecimal> {
    match v {
        Value::Int(n) => Some(n.to_decimal()),
        Value::Decimal(d) => Some(BigDecimal::clone(d)),
        _ => None,
    }
}

pub(super) fn is_decimal(v: &Value) -> bool {
    matches!(v, Value::Decimal(_))
}

pub(super) fn is_numeric(v: &Value) -> bool {
    matches!(v, Value::Int(_) | Value::Float(_) | Value::Decimal(_))
}

pub(super) fn is_float(v: &Value) -> bool {
    matches!(v, Value::Float(_))
}

pub(crate) fn is_nan(v: &Value) -> bool {
    matches!(v, Value::Float(f) if f.is_nan())
}
