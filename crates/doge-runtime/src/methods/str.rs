use crate::args::take;
use crate::codec;
use crate::error::{DogeError, DogeResult};
use crate::value::{Str, Value};

/// Kept in step with the `match` below by a unit test.
pub(super) const STR_METHODS: &[&str] = &["from_b64", "from_b64url", "from_hex"];

/// Invalid base64 or hex text is a catchable `ValueError`.
pub(super) fn str_method(text: &Str, name: &str, args: Vec<Value>) -> DogeResult {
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
        let ok = str_method(&Str::from("aGk="), "from_b64", vec![]).unwrap();
        assert!(matches!(ok, Value::Bytes(b) if &*b == b"hi"));
        assert_eq!(
            str_method(&Str::from("aGk"), "from_b64", vec![])
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn from_b64url_round_trips_and_rejects() {
        let ok = str_method(&Str::from("-_8"), "from_b64url", vec![]).unwrap();
        assert!(matches!(ok, Value::Bytes(b) if *b == [0xfb, 0xff]));
        assert_eq!(
            str_method(&Str::from("+/8"), "from_b64url", vec![])
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn from_hex_round_trips_and_rejects() {
        let ok = str_method(&Str::from("6869"), "from_hex", vec![]).unwrap();
        assert!(matches!(ok, Value::Bytes(b) if &*b == b"hi"));
        assert_eq!(
            str_method(&Str::from("zz"), "from_hex", vec![])
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn unknown_method_is_an_attr_error() {
        assert_eq!(
            str_method(&Str::from("x"), "nope", vec![])
                .unwrap_err()
                .kind,
            ErrorKind::AttrError
        );
    }
}
