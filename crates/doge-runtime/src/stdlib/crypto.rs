//! A deliberately tiny, hard-to-misuse surface. `token` draws from the OS CSPRNG,
//! independent of the predictable `roll` PRNG; `same` compares in constant time
//! so secrets never leak via timing; passwords are stored as Argon2id PHC
//! strings, never as a fast digest.

use argon2::{Algorithm, Argon2, Block, Params, Version};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256, Sha512};
use subtle::ConstantTimeEq;

use crate::args::{int_arg, needs, str_arg};
use crate::codec::{b64_bare_decode, b64_bare_encode};
use crate::error::{DogeError, DogeResult};
use crate::ops::try_vec_with_capacity;
use crate::value::Value;

/// RFC 9106 §3.1 recommends 128 bits of salt.
const SALT_BYTES: usize = 16;

/// What a hash written by [`crypto_hash_password`] looks like, for the hint.
const PHC_SHAPE: &str = "$argon2id$v=19$m=19456,t=2,p=1$<salt>$<hash>";

/// A token is a key or a nonce, so this is far past any real need; the cap keeps
/// a typo'd length from asking the OS for gigabytes of randomness.
const MAX_TOKEN_BYTES: i64 = 1 << 20;

fn str_or_bytes<'a>(fname: &str, v: &'a Value) -> DogeResult<&'a [u8]> {
    match v {
        Value::Str(s) => Ok(s.as_bytes()),
        Value::Bytes(b) => Ok(b),
        _ => Err(needs(format_args!("crypto.{fname}"), "a Str or Bytes", v)),
    }
}

pub fn crypto_sha256(data: &Value) -> DogeResult {
    let digest = Sha256::digest(str_or_bytes("sha256", data)?);
    Ok(Value::bytes(digest))
}

pub fn crypto_sha512(data: &Value) -> DogeResult {
    let digest = Sha512::digest(str_or_bytes("sha512", data)?);
    Ok(Value::bytes(digest))
}

pub fn crypto_hmac_sha256(key: &Value, data: &Value) -> DogeResult {
    let key = str_or_bytes("hmac_sha256", key)?;
    let data = str_or_bytes("hmac_sha256", data)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(key)
        .map_err(|_| DogeError::value_error("crypto.hmac_sha256 could not build the HMAC key"))?;
    mac.update(data);
    Ok(Value::bytes(mac.finalize().into_bytes()))
}

pub fn crypto_token(n: &Value) -> DogeResult {
    let n = int_arg("crypto.token", n)?;
    if n <= 0 {
        return Err(DogeError::value_error(format!(
            "crypto.token needs a positive length, got {n}"
        )));
    }
    if n > MAX_TOKEN_BYTES {
        return Err(DogeError::value_error(format!(
            "crypto.token draws at most {MAX_TOKEN_BYTES} bytes (1 MiB) at once, got {n}"
        ))
        .with_hint("for more, draw several tokens and join them with +"));
    }
    let len = n as usize;
    let mut buf = try_vec_with_capacity(len, || {
        format!("crypto.token({n}) needs more memory than is available")
    })?;
    buf.resize(len, 0u8);
    getrandom::getrandom(&mut buf)
        .map_err(|_| DogeError::io_error("crypto.token could not read the OS random source"))?;
    Ok(Value::bytes(buf))
}

/// Argon2id with OWASP's baseline cost (19 MiB, 2 passes, 1 lane) and a fresh
/// 16-byte salt from the OS, as a PHC string that carries everything
/// [`crypto_verify_password`] needs.
pub fn crypto_hash_password(password: &Value) -> DogeResult {
    let password = str_or_bytes("hash_password", password)?;
    let mut salt = [0u8; SALT_BYTES];
    getrandom::getrandom(&mut salt).map_err(|_| {
        DogeError::io_error("crypto.hash_password could not read the OS random source")
    })?;
    let params = Params::default();
    let mut hash = [0u8; Params::DEFAULT_OUTPUT_LEN];
    argon2_into(
        "crypto.hash_password",
        Algorithm::Argon2id,
        Version::V0x13,
        &params,
        password,
        &salt,
        &mut hash,
    )?;
    Ok(Value::str(format!(
        "${}$v={}$m={},t={},p={}${}${}",
        Algorithm::Argon2id.as_str(),
        u32::from(Version::V0x13),
        params.m_cost(),
        params.t_cost(),
        params.p_cost(),
        b64_bare_encode(&salt),
        b64_bare_encode(&hash)
    )))
}

/// Whether `password` is the one `hash` was made from, compared in constant
/// time. Any Argon2 PHC string verifies, so a stored hash keeps working when the
/// cost it was made with changes. A hash that is not one is a `ValueError`.
pub fn crypto_verify_password(password: &Value, hash: &Value) -> DogeResult {
    let password = str_or_bytes("verify_password", password)?;
    let text = str_arg("crypto.verify_password", hash)?;
    let phc = parse_phc(text).ok_or_else(|| {
        DogeError::value_error(format!(
            "crypto.verify_password needs a hash made by crypto.hash_password, a PHC string like \"{PHC_SHAPE}\"; this hash is not one"
        ))
    })?;
    let mut computed = vec![0u8; phc.hash.len()];
    argon2_into(
        "crypto.verify_password",
        phc.algorithm,
        phc.version,
        &phc.params,
        password,
        &phc.salt,
        &mut computed,
    )?;
    Ok(Value::Bool(bool::from(computed.ct_eq(&phc.hash))))
}

/// The working memory is reserved fallibly, so a hash asking for more than the
/// machine has is a catchable error rather than an abort.
fn argon2_into(
    label: &str,
    algorithm: Algorithm,
    version: Version,
    params: &Params,
    password: &[u8],
    salt: &[u8],
    out: &mut [u8],
) -> DogeResult<()> {
    let blocks = params.block_count();
    let mut memory = try_vec_with_capacity(blocks, || {
        format!(
            "{label} needs {} MiB of memory for this hash, more than is available",
            blocks / 1024
        )
    })?;
    memory.resize(blocks, Block::default());
    Argon2::new(algorithm, version, params.clone())
        .hash_password_into_with_memory(password, salt, out, &mut memory)
        .map_err(|_| {
            DogeError::value_error(format!(
                "{label} cannot use this password or hash: Argon2 takes a password under 4 GiB and a salt of 8 bytes or more"
            ))
        })
}

struct Phc {
    algorithm: Algorithm,
    version: Version,
    params: Params,
    salt: Vec<u8>,
    hash: Vec<u8>,
}

/// `$<algorithm>$v=<version>$m=<KiB>,t=<passes>,p=<lanes>$<salt>$<hash>`, salt and
/// hash in unpadded base64.
fn parse_phc(text: &str) -> Option<Phc> {
    let mut fields = text.strip_prefix('$')?.split('$');
    let algorithm = Algorithm::new(fields.next()?).ok()?;
    let version = match fields.next()? {
        "v=19" => Version::V0x13,
        "v=16" => Version::V0x10,
        _ => return None,
    };
    let mut costs = fields.next()?.split(',');
    let mut cost = |name: &str| -> Option<u32> {
        let digits = costs.next()?.strip_prefix(name)?.strip_prefix('=')?;
        let canonical = !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && (digits == "0" || !digits.starts_with('0'));
        canonical.then(|| digits.parse().ok()).flatten()
    };
    let (m, t, p) = (cost("m")?, cost("t")?, cost("p")?);
    if costs.next().is_some() {
        return None;
    }
    let salt = b64_bare_decode(fields.next()?).ok()?;
    let hash = b64_bare_decode(fields.next()?).ok()?;
    if fields.next().is_some() {
        return None;
    }
    let params = Params::new(m, t, p, Some(hash.len())).ok()?;
    Some(Phc {
        algorithm,
        version,
        params,
        salt,
        hash,
    })
}

pub fn crypto_same(a: &Value, b: &Value) -> DogeResult {
    let a = str_or_bytes("same", a)?;
    let b = str_or_bytes("same", b)?;
    let equal = a.len() == b.len() && bool::from(a.ct_eq(b));
    Ok(Value::Bool(equal))
}

#[cfg(test)]
mod tests {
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
        let reference =
            "$argon2i$v=19$m=65536,t=2,p=4$c29tZXNhbHQ$RdescudvJCsgt3ub+b+dWRWJTmaaJObG";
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
}
