use super::*;
use crate::error::ErrorKind;

fn hex(v: &Value) -> String {
    match v {
        Value::Bytes(b) => b.iter().map(|byte| format!("{byte:02x}")).collect(),
        _ => panic!("expected Bytes"),
    }
}

fn as_bool(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        _ => panic!("expected Bool"),
    }
}

#[test]
fn sha256_matches_known_vector() {
    let empty = crypto_sha256(&Value::str("")).unwrap();
    assert_eq!(
        hex(&empty),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    let abc = crypto_sha256(&Value::str("abc")).unwrap();
    assert_eq!(
        hex(&abc),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn sha256_str_and_bytes_agree() {
    let from_str = crypto_sha256(&Value::str("doge")).unwrap();
    let from_bytes = crypto_sha256(&Value::bytes(b"doge")).unwrap();
    assert_eq!(hex(&from_str), hex(&from_bytes));
}

#[test]
fn hmac_sha256_matches_rfc4231_vector() {
    // RFC 4231 test case 2: key = "Jefe", data = "what do ya want for nothing?"
    let mac = crypto_hmac_sha256(
        &Value::str("Jefe"),
        &Value::str("what do ya want for nothing?"),
    )
    .unwrap();
    assert_eq!(
        hex(&mac),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
}

#[test]
fn token_has_requested_length_and_varies() {
    let a = crypto_token(&Value::int(16)).unwrap();
    let b = crypto_token(&Value::int(16)).unwrap();
    match (&a, &b) {
        (Value::Bytes(x), Value::Bytes(y)) => {
            assert_eq!(x.len(), 16);
            assert_eq!(y.len(), 16);
            assert_ne!(x, y, "two secure draws must differ");
        }
        _ => panic!("expected Bytes"),
    }
}

#[test]
fn token_rejects_non_positive_length() {
    assert_eq!(
        crypto_token(&Value::int(0)).unwrap_err().kind,
        ErrorKind::ValueError
    );
    assert_eq!(
        crypto_token(&Value::int(-1)).unwrap_err().kind,
        ErrorKind::ValueError
    );
}

#[test]
fn token_draws_up_to_the_cap_and_rejects_more() {
    match crypto_token(&Value::int(MAX_TOKEN_BYTES)).unwrap() {
        Value::Bytes(b) => assert_eq!(b.len(), 1 << 20),
        _ => panic!("expected Bytes"),
    }
    for n in [MAX_TOKEN_BYTES + 1, 1 << 62] {
        let err = crypto_token(&Value::int(n)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert!(err.message.contains("at most 1048576 bytes"), "{err}");
    }
}

#[test]
fn same_compares_content_and_accepts_str_or_bytes() {
    assert!(as_bool(
        &crypto_same(&Value::str("secret"), &Value::str("secret")).unwrap()
    ));
    assert!(!as_bool(
        &crypto_same(&Value::str("secret"), &Value::str("secreT")).unwrap()
    ));
    assert!(!as_bool(
        &crypto_same(&Value::str("ab"), &Value::str("abc")).unwrap()
    ));
    assert!(as_bool(
        &crypto_same(&Value::str("hi"), &Value::bytes(b"hi")).unwrap()
    ));
}

#[test]
fn wrong_types_are_type_errors() {
    assert_eq!(
        crypto_sha256(&Value::int(123)).unwrap_err().kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        crypto_hmac_sha256(&Value::int(1), &Value::str("x"))
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        crypto_same(&Value::int(1), &Value::str("x"))
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        crypto_token(&Value::str("16")).unwrap_err().kind,
        ErrorKind::TypeError
    );
}

fn verify(password: &str, hash: &str) -> DogeResult {
    crypto_verify_password(&Value::str(password), &Value::str(hash))
}

#[test]
fn sha512_matches_known_vector() {
    assert_eq!(
        hex(&crypto_sha512(&Value::str("abc")).unwrap()),
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
         2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    );
}

#[test]
fn a_password_hash_verifies_only_its_own_password() {
    let hash = crypto_hash_password(&Value::str("hunter2")).unwrap();
    let Value::Str(text) = &hash else {
        panic!("expected a Str")
    };
    assert!(
        text.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
        "{text}"
    );
    assert!(as_bool(&verify("hunter2", text).unwrap()));
    assert!(!as_bool(&verify("hunter3", text).unwrap()));
    let again = crypto_hash_password(&Value::str("hunter2")).unwrap();
    assert_ne!(
        hash.to_string(),
        again.to_string(),
        "each hash gets its own salt"
    );
}

/// The reference implementation's README example, so the PHC string reads
/// the same way every other Argon2 library writes it.
#[test]
fn verifies_a_hash_from_the_reference_implementation() {
    let reference = "$argon2i$v=19$m=65536,t=2,p=4$c29tZXNhbHQ$RdescudvJCsgt3ub+b+dWRWJTmaaJObG";
    assert!(as_bool(&verify("password", reference).unwrap()));
    assert!(!as_bool(&verify("passw0rd", reference).unwrap()));
}

#[test]
fn a_malformed_hash_is_a_value_error() {
    for bad in [
        "",
        "hunter2",
        "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHQ",
        "$argon2x$v=19$m=19456,t=2,p=1$c29tZXNhbHQ$RdescudvJCsgt3ub",
        "$argon2id$v=18$m=19456,t=2,p=1$c29tZXNhbHQ$RdescudvJCsgt3ub",
        "$argon2id$v=19$t=2,m=19456,p=1$c29tZXNhbHQ$RdescudvJCsgt3ub",
        "$argon2id$v=19$m=019456,t=2,p=1$c29tZXNhbHQ$RdescudvJCsgt3ub",
        "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHQ=$RdescudvJCsgt3ub",
        "$argon2id$v=19$m=19456,t=0,p=1$c29tZXNhbHQ$RdescudvJCsgt3ub",
        "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHQ$RdescudvJCsgt3ub$x",
    ] {
        let err = verify("x", bad).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError, "{bad}");
    }
    assert_eq!(
        verify("x", "hunter2").unwrap_err().message,
        "crypto.verify_password needs a hash made by crypto.hash_password, a PHC string like \"$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>\"; this hash is not one"
    );
    assert_eq!(
        crypto_verify_password(&Value::str("x"), &Value::bytes(b"x"))
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
}
