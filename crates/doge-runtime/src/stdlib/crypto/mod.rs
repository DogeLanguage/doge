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
mod tests;
