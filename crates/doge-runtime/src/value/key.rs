//! The key types: what a Dict key or a Set element may be. Each has exact
//! equality and a hash, so a lookup never depends on how a number was spelled.
//! Float and Decimal are left out because `1 == 1.0` holds, so a Float key would
//! either alias the Int key or contradict `==`.

use std::fmt;

use super::{Int, Str, Value};
use crate::error::{DogeError, DogeResult};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Int(Int),
    Str(Str),
    Bool(bool),
    None,
}

impl Key {
    /// A value of any other type is a catchable `TypeError`, whether it is being
    /// stored, looked up, tested with `in`, or removed.
    pub fn of(value: &Value) -> DogeResult<Key> {
        match value {
            Value::Int(n) => Ok(Key::Int(n.clone())),
            Value::Str(s) => Ok(Key::Str(s.clone())),
            Value::Bool(b) => Ok(Key::Bool(*b)),
            Value::None => Ok(Key::None),
            other => Err(not_a_key(other)),
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Key::Int(n) => Value::Int(n.clone()),
            Key::Str(s) => Value::Str(s.clone()),
            Key::Bool(b) => Value::Bool(*b),
            Key::None => Value::None,
        }
    }

    pub fn as_str(&self) -> Option<&Str> {
        match self {
            Key::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The text of a Str key, for matching option names.
    pub fn as_text(&self) -> Option<&str> {
        self.as_str().map(Str::as_str)
    }
}

fn not_a_key(value: &Value) -> DogeError {
    let err = DogeError::type_error(format!(
        "Set elements and Dict keys are Int, Str, Bool, or none, got {}",
        value.describe()
    ));
    match value {
        Value::Float(_) | Value::Decimal(_) => err.with_hint("convert it first: int(x) or str(x)"),
        _ => err.with_hint("key it by something that names it: a Str, or an Int id"),
    }
}

impl From<Str> for Key {
    fn from(s: Str) -> Key {
        Key::Str(s)
    }
}

impl From<&str> for Key {
    fn from(s: &str) -> Key {
        Key::Str(Str::from(s))
    }
}

impl From<String> for Key {
    fn from(s: String) -> Key {
        Key::Str(Str::from(s))
    }
}

/// As the key reads back in source: a Str quoted, anything else as it prints.
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::Str(s) => write!(f, "{}", Value::Str(s.clone()).repr()),
            Key::Int(n) => write!(f, "{n}"),
            Key::Bool(b) => write!(f, "{b}"),
            Key::None => f.write_str("none"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn the_four_key_types_are_distinct_keys() {
        let keys = [
            Key::of(&Value::int(1)).unwrap(),
            Key::of(&Value::Bool(true)).unwrap(),
            Key::of(&Value::str("1")).unwrap(),
            Key::of(&Value::None).unwrap(),
        ];
        for (i, a) in keys.iter().enumerate() {
            for (j, b) in keys.iter().enumerate() {
                assert_eq!(i == j, a == b);
            }
        }
    }

    #[test]
    fn a_float_is_not_a_key() {
        let err = Key::of(&Value::Float(1.0)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(
            err.message,
            "Set elements and Dict keys are Int, Str, Bool, or none, got a Float"
        );
    }

    #[test]
    fn a_big_int_key_equals_the_same_big_int() {
        let big = || Value::int(num_bigint::BigInt::from(u64::MAX) * 3);
        assert!(Key::of(&big()).unwrap() == Key::of(&big()).unwrap());
    }
}
