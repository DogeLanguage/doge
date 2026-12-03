//! Hand-written to keep the dependency set minimal. Base64 is RFC 4648: the
//! standard alphabet with `=` padding (§4), and the URL-safe alphabet (§5),
//! written unpadded as tokens in URLs are. Decoders accept only the canonical
//! form (§3.5: the bits past the last byte must be zero) and return `Err(())` on
//! anything else so the calling member can raise a catchable `ValueError`.

const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_SAFE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Padding {
    Required,
    Optional,
    Forbidden,
}

/// Standard alphabet, padded.
pub(crate) fn b64_encode(bytes: &[u8]) -> String {
    encode(bytes, STANDARD, true)
}

/// Standard alphabet, padded.
pub(crate) fn b64_decode(s: &str) -> Result<Vec<u8>, ()> {
    decode(s, STANDARD, Padding::Required)
}

/// URL-safe alphabet, unpadded.
pub(crate) fn b64url_encode(bytes: &[u8]) -> String {
    encode(bytes, URL_SAFE, false)
}

/// URL-safe alphabet; the padding may be left off, but if present it must be
/// exactly right.
pub(crate) fn b64url_decode(s: &str) -> Result<Vec<u8>, ()> {
    decode(s, URL_SAFE, Padding::Optional)
}

/// Standard alphabet, unpadded: the "B64" of PHC password-hash strings.
pub(crate) fn b64_bare_encode(bytes: &[u8]) -> String {
    encode(bytes, STANDARD, false)
}

pub(crate) fn b64_bare_decode(s: &str) -> Result<Vec<u8>, ()> {
    decode(s, STANDARD, Padding::Forbidden)
}

fn encode(bytes: &[u8], alphabet: &[u8; 64], pad: bool) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        for slot in 0..4 {
            if slot <= chunk.len() {
                out.push(alphabet[((triple >> (18 - 6 * slot)) & 0x3f) as usize] as char);
            } else if pad {
                out.push('=');
            }
        }
    }
    out
}

fn decode(s: &str, alphabet: &[u8; 64], padding: Padding) -> Result<Vec<u8>, ()> {
    let data = s.trim_end_matches('=');
    let pad_len = s.len() - data.len();
    let tail = data.len() % 4;
    if tail == 1 {
        return Err(());
    }
    let pad_needed = (4 - tail) % 4;
    let pad_ok = match padding {
        Padding::Required => pad_len == pad_needed,
        Padding::Optional => pad_len == 0 || pad_len == pad_needed,
        Padding::Forbidden => pad_len == 0,
    };
    if !pad_ok {
        return Err(());
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 2);
    for quartet in data.as_bytes().chunks(4) {
        let mut acc = 0u32;
        for &c in quartet {
            acc = (acc << 6) | u32::from(b64_value(alphabet, c)?);
        }
        let leftover_bits = 6 * quartet.len() % 8;
        if acc & ((1 << leftover_bits) - 1) != 0 {
            return Err(());
        }
        acc >>= leftover_bits;
        let byte_count = 6 * quartet.len() / 8;
        for i in (0..byte_count).rev() {
            out.push((acc >> (8 * i)) as u8);
        }
    }
    Ok(out)
}

/// Accepts either case.
pub(crate) fn hex_decode(s: &str) -> Result<Vec<u8>, ()> {
    let bytes = s.as_bytes();
    if bytes.len() % 2 != 0 {
        return Err(());
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks(2) {
        out.push((hex_value(pair[0])? << 4) | hex_value(pair[1])?);
    }
    Ok(out)
}

/// The alphabets differ only in their last two symbols.
fn b64_value(alphabet: &[u8; 64], c: u8) -> Result<u8, ()> {
    match c {
        b'A'..=b'Z' => Ok(c - b'A'),
        b'a'..=b'z' => Ok(c - b'a' + 26),
        b'0'..=b'9' => Ok(c - b'0' + 52),
        _ if c == alphabet[62] => Ok(62),
        _ if c == alphabet[63] => Ok(63),
        _ => Err(()),
    }
}

fn hex_value(c: u8) -> Result<u8, ()> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn b64_known_vectors() {
        assert_eq!(b64_encode(b""), "");
        assert_eq!(b64_encode(b"f"), "Zg==");
        assert_eq!(b64_encode(b"fo"), "Zm8=");
        assert_eq!(b64_encode(b"foo"), "Zm9v");
        assert_eq!(b64_encode(b"hi"), "aGk=");
        assert_eq!(b64_encode("héllo".as_bytes()), "aMOpbGxv");
    }

    #[test]
    fn b64_round_trips_every_length() {
        for len in 0..64usize {
            let data: Vec<u8> = (0..len).map(|n| (n * 7 % 256) as u8).collect();
            assert_eq!(b64_decode(&b64_encode(&data)).unwrap(), data);
        }
    }

    #[test]
    fn b64_rejects_malformed() {
        assert!(b64_decode("aGk").is_err()); // length not a multiple of 4
        assert!(b64_decode("aG!=").is_err()); // stray character
        assert!(b64_decode("a=k=").is_err()); // padding before the final quartet
        assert!(b64_decode("aGk=aGk=").is_err()); // padded interior quartet
        assert_eq!(b64_decode("Zm9vYmE=").unwrap(), b"fooba"); // interior quartet + padded tail
        assert!(b64_decode("=aGk").is_err()); // leading padding
    }

    #[test]
    fn b64_rejects_non_canonical_trailing_bits_and_wrong_padding() {
        assert_eq!(b64_decode("aGk=").unwrap(), b"hi");
        assert!(b64_decode("aGl=").is_err()); // nonzero bits past the last byte
        assert!(b64_decode("Zh==").is_err());
        assert!(b64_decode("Zg=").is_err()); // one `=` short
        assert!(b64_decode("Zg===").is_err());
        assert!(b64_decode("Zg").is_err()); // standard needs its padding
        assert!(b64_decode("A===").is_err()); // one symbol is never a byte
        assert!(b64_decode("aG-_").is_err()); // URL-safe symbols
    }

    #[test]
    fn b64url_is_unpadded_and_url_safe() {
        assert_eq!(b64url_encode(&[0xfb, 0xff]), "-_8");
        assert_eq!(b64url_encode(b"hi"), "aGk");
        assert_eq!(b64url_decode("-_8").unwrap(), vec![0xfb, 0xff]);
        assert_eq!(b64url_decode("-_8=").unwrap(), vec![0xfb, 0xff]);
        assert!(b64url_decode("-_8==").is_err());
        assert!(b64url_decode("+/8").is_err());
        assert!(b64url_decode("-_9").is_err()); // nonzero trailing bits
        for len in 0..64usize {
            let data: Vec<u8> = (0..len).map(|n| (n * 37 % 256) as u8).collect();
            assert_eq!(b64url_decode(&b64url_encode(&data)).unwrap(), data);
        }
    }

    #[test]
    fn bare_b64_has_no_padding() {
        assert_eq!(b64_bare_encode(b"hi"), "aGk");
        assert_eq!(b64_bare_decode("aGk").unwrap(), b"hi");
        assert!(b64_bare_decode("aGk=").is_err());
    }

    #[test]
    fn hex_round_trips_and_rejects() {
        assert_eq!(hex_decode("6869").unwrap(), b"hi");
        assert_eq!(hex_decode("00FF").unwrap(), vec![0x00, 0xff]);
        assert_eq!(hex_decode("").unwrap(), Vec::<u8>::new());
        assert!(hex_decode("abc").is_err()); // odd length
        assert!(hex_decode("zz").is_err()); // non-hex digit
    }
}
