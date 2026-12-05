use super::{found_at, BuiltinMethod};
use crate::args::{needs, search_start, take, take_opt};
use crate::codec;
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

/// Kept in step with the `match` below by a unit test.
pub(super) const BYTES_METHODS: &[BuiltinMethod] = methods![
    hex(),
    b64(),
    b64url(),
    decode(),
    index_of(needle; start),
    split(sep),
    contains(needle),
];

/// `decode` of invalid UTF-8 is a catchable `ValueError`.
pub(super) fn bytes_method(bytes: &[u8], name: &str, args: Vec<Value>) -> DogeResult {
    match name {
        "hex" => {
            let [] = take("Bytes", name, args)?;
            let mut out = String::with_capacity(bytes.len().saturating_mul(2));
            for byte in bytes.iter() {
                out.push_str(&format!("{byte:02x}"));
            }
            Ok(Value::str(out))
        }
        "b64" => {
            let [] = take("Bytes", name, args)?;
            Ok(Value::str(codec::b64_encode(bytes)))
        }
        "b64url" => {
            let [] = take("Bytes", name, args)?;
            Ok(Value::str(codec::b64url_encode(bytes)))
        }
        "decode" => {
            let [] = take("Bytes", name, args)?;
            match std::str::from_utf8(bytes) {
                Ok(text) => Ok(Value::str(text)),
                Err(_) => Err(DogeError::value_error(
                    "cannot decode these Bytes as text (not valid UTF-8)",
                )),
            }
        }
        // An empty needle is present at `start`, matching `in`.
        "index_of" => {
            let ([needle], start) = take_opt("Bytes", name, args)?;
            let Value::Bytes(needle) = &needle else {
                return Err(needs("Bytes.index_of", "a Bytes needle", &needle));
            };
            let start = search_start("Bytes.index_of", start.as_ref(), bytes.len())?;
            let at = bytes.get(start..).and_then(|rest| {
                if needle.is_empty() {
                    Some(0)
                } else {
                    find(rest, needle)
                }
            });
            Ok(found_at(at.map(|p| p.saturating_add(start))))
        }
        "split" => {
            let [sep] = take("Bytes", name, args)?;
            let Value::Bytes(sep) = &sep else {
                return Err(needs("Bytes.split", "a Bytes separator", &sep));
            };
            if sep.is_empty() {
                return Err(DogeError::value_error("cannot split on an empty Bytes"));
            }
            let mut pieces = Vec::new();
            let mut rest = bytes;
            while let Some((piece, tail)) = split_once(rest, sep) {
                pieces.push(Value::bytes(piece));
                rest = tail;
            }
            pieces.push(Value::bytes(rest));
            Ok(Value::list(pieces))
        }
        // An empty needle is present, matching `in`.
        "contains" => {
            let [needle] = take("Bytes", name, args)?;
            let Value::Bytes(needle) = &needle else {
                return Err(needs("Bytes.contains", "a Bytes needle", &needle));
            };
            let found = needle.is_empty()
                || (needle.len() <= bytes.len()
                    && bytes.windows(needle.len()).any(|w| w == &needle[..]));
            Ok(Value::Bool(found))
        }
        "find" => Err(DogeError::attr_error("a Bytes has no method find")
            .with_hint("use index_of(needle), which gives none when the needle is absent")),
        _ => Err(DogeError::attr_error(format!(
            "a Bytes has no method {name}"
        ))),
    }
}

/// Where a non-empty `needle` first starts in `hay`.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The bytes before and after the first non-empty `sep` in `hay`.
fn split_once<'a>(hay: &'a [u8], sep: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    let (piece, tail) = hay.split_at_checked(find(hay, sep)?)?;
    Some((piece, tail.strip_prefix(sep)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn on_bytes(recv: &Value, name: &str, args: Vec<Value>) -> DogeResult {
        let Value::Bytes(bytes) = recv else {
            panic!("not Bytes: {recv:?}");
        };
        bytes_method(bytes, name, args)
    }

    #[test]
    fn hex_renders_lowercase() {
        let b = Value::bytes([0x00, 0xff, 0x68, 0x69]);
        assert!(matches!(on_bytes(&b, "hex", vec![]).unwrap(), Value::Str(s) if &*s == "00ff6869"));
    }

    #[test]
    fn b64url_renders_url_safe_unpadded() {
        let b = Value::bytes([0xfb, 0xff]);
        assert!(matches!(on_bytes(&b, "b64url", vec![]).unwrap(), Value::Str(s) if &*s == "-_8"));
    }

    #[test]
    fn b64_renders_standard_padded() {
        let b = Value::bytes("hi".as_bytes());
        assert!(matches!(on_bytes(&b, "b64", vec![]).unwrap(), Value::Str(s) if &*s == "aGk="));
        let empty = Value::bytes([]);
        assert!(matches!(on_bytes(&empty, "b64", vec![]).unwrap(), Value::Str(s) if s.is_empty()));
    }

    #[test]
    fn decode_round_trips_utf8_and_rejects_invalid() {
        let b = Value::bytes("héllo".as_bytes());
        assert!(matches!(on_bytes(&b, "decode", vec![]).unwrap(), Value::Str(s) if &*s == "héllo"));
        let bad = Value::bytes([0xff, 0xfe]);
        assert_eq!(
            on_bytes(&bad, "decode", vec![]).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn unknown_method_is_an_attr_error() {
        let b = Value::bytes([1, 2, 3]);
        assert_eq!(
            on_bytes(&b, "nope", vec![]).unwrap_err().kind,
            ErrorKind::AttrError
        );
    }

    fn as_int(v: Value) -> i64 {
        use bigdecimal::ToPrimitive;
        match v {
            Value::Int(n) => n.to_i64().expect("small int"),
            other => panic!("expected an Int, got {other:?}"),
        }
    }

    fn as_bytes(v: &Value) -> Vec<u8> {
        match v {
            Value::Bytes(b) => b.to_vec(),
            other => panic!("expected Bytes, got {other:?}"),
        }
    }

    fn found(recv: &Value, args: Vec<Value>) -> Option<i64> {
        match on_bytes(recv, "index_of", args).unwrap() {
            Value::None => None,
            other => Some(as_int(other)),
        }
    }

    #[test]
    fn index_of_returns_offset_or_none() {
        let body = Value::bytes("--X--preamble--X--payload".as_bytes());
        let needle = Value::bytes("--X--".as_bytes());
        assert_eq!(found(&body, vec![needle.clone()]), Some(0));
        assert_eq!(found(&body, vec![needle.clone(), Value::int(1)]), Some(13));
        assert_eq!(
            found(&body, vec![needle.clone(), Value::int(-12)]),
            Some(13)
        );
        assert_eq!(found(&body, vec![needle, Value::int(14)]), None);
        assert_eq!(found(&body, vec![Value::bytes("zzz".as_bytes())]), None);
    }

    #[test]
    fn index_of_finds_an_empty_needle_at_start_up_to_the_end() {
        let b = Value::bytes([1, 2, 3]);
        assert_eq!(found(&b, vec![Value::bytes([])]), Some(0));
        assert_eq!(found(&b, vec![Value::bytes([]), Value::int(3)]), Some(3));
        assert_eq!(found(&b, vec![Value::bytes([]), Value::int(99)]), None);
    }

    #[test]
    fn index_of_needs_a_bytes_and_valid_arity() {
        let b = Value::bytes([1, 2, 3]);
        assert_eq!(
            on_bytes(&b, "index_of", vec![Value::int(1)])
                .unwrap_err()
                .kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            on_bytes(&b, "index_of", vec![]).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }

    #[test]
    fn find_points_at_index_of() {
        let err = on_bytes(&Value::bytes([1]), "find", vec![]).unwrap_err();
        assert_eq!(err.kind, ErrorKind::AttrError);
        assert!(err.hint().is_some_and(|hint| hint.contains("index_of")));
    }

    #[test]
    fn split_keeps_empty_pieces_and_rejects_empty_sep() {
        let body = Value::bytes("--X--preamble--X--payload".as_bytes());
        let sep = Value::bytes("--X--".as_bytes());
        match on_bytes(&body, "split", vec![sep]).unwrap() {
            Value::List(items) => {
                let items = items.borrow();
                assert_eq!(items.len(), 3);
                assert!(as_bytes(&items[0]).is_empty());
                assert_eq!(as_bytes(&items[1]), b"preamble");
                assert_eq!(as_bytes(&items[2]), b"payload");
            }
            other => panic!("expected a list, got {other:?}"),
        }
        assert_eq!(
            on_bytes(&body, "split", vec![Value::bytes([])])
                .unwrap_err()
                .kind,
            ErrorKind::ValueError
        );
    }

    #[test]
    fn contains_reports_sub_slice_presence() {
        let body = Value::bytes("--X--payload".as_bytes());
        assert!(matches!(
            on_bytes(&body, "contains", vec![Value::bytes("payload".as_bytes())]).unwrap(),
            Value::Bool(true)
        ));
        assert!(matches!(
            on_bytes(&body, "contains", vec![Value::bytes("zzz".as_bytes())]).unwrap(),
            Value::Bool(false)
        ));
        assert!(matches!(
            on_bytes(&body, "contains", vec![Value::bytes([])]).unwrap(),
            Value::Bool(true)
        ));
    }
}
