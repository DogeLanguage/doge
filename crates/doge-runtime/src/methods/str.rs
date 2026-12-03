use crate::args::take;
use crate::codec;
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

/// Kept in step with the `match` below by a unit test.
pub(super) const STR_METHODS: &[&str] = &["from_b64", "from_b64url", "from_hex"];

/// Invalid base64 or hex text is a catchable `ValueError`.
pub(super) fn str_method(recv: &Value, name: &str, args: Vec<Value>) -> DogeResult {
    let Value::Str(text) = recv else {
        unreachable!("compiler bug: str_method called on a non-Str")
    };
    match name {
        "from_b64" => {
            let [] = take("Str", name, args)?;
            codec::b64_decode(text).map(Value::bytes).map_err(|_| {
                DogeError::value_error("cannot decode this Str as Bytes (not valid base64)")
            })
        }
        "from_b64url" => {
            let [] = take("Str", name, args)?;
            codec::b64url_decode(text).map(Value::bytes).map_err(|_| {
                DogeError::value_error(
                    "cannot decode this Str as Bytes (not valid URL-safe base64)",
                )
            })
        }
        "from_hex" => {
            let [] = take("Str", name, args)?;
            codec::hex_decode(text).map(Value::bytes).map_err(|_| {
                DogeError::value_error("cannot decode this Str as Bytes (not valid hex)")
            })
        }
        _ => Err(DogeError::attr_error(format!("a Str has no method {name}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn from_b64_round_trips_and_rejects() {
        let ok = str_method(&Value::str("aGk="), "from_b64", vec![]).unwrap();
        assert!(matches!(ok, Value::Bytes(b) if &*b == b"hi"));
        assert_eq!(
            str_method(&Value::str("aGk"), "from_b64", vec![])
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn from_b64url_round_trips_and_rejects() {
        let ok = str_method(&Value::str("-_8"), "from_b64url", vec![]).unwrap();
        assert!(matches!(ok, Value::Bytes(b) if *b == [0xfb, 0xff]));
        assert_eq!(
            str_method(&Value::str("+/8"), "from_b64url", vec![])
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn from_hex_round_trips_and_rejects() {
        let ok = str_method(&Value::str("6869"), "from_hex", vec![]).unwrap();
        assert!(matches!(ok, Value::Bytes(b) if &*b == b"hi"));
        assert_eq!(
            str_method(&Value::str("zz"), "from_hex", vec![])
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn unknown_method_is_an_attr_error() {
        assert_eq!(
            str_method(&Value::str("x"), "nope", vec![])
                .unwrap_err()
                .kind,
            ErrorKind::AttrError
        );
    }
}
