//! The constant pool: each Str and big Int literal is built once per interpreter
//! (a pup has its own) and shared at every evaluation after, as a compiled
//! program's pool is. Every other literal is a plain value with nothing to build.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use doge_runtime::Value;

/// Values by the address of their literal's text in the AST, which outlives
/// every evaluation of it. A hit is checked against the literal, so an address
/// a dropped REPL entry freed and a new one reuses rebuilds the value instead
/// of answering with another literal's.
#[derive(Default)]
pub(crate) struct Literals {
    values: HashMap<usize, Value, BuildHasherDefault<AddressHasher>>,
}

impl Literals {
    /// The value of the literal at `address`: the pooled one when `is_it` accepts
    /// it, else a `fresh` one, pooled from now on. Kept out of line, so `eval`'s
    /// frame does not grow with it.
    #[inline(never)]
    pub(crate) fn shared(
        &mut self,
        address: usize,
        fresh: impl FnOnce() -> Value,
        is_it: impl FnOnce(&Value) -> bool,
    ) -> Value {
        match self.values.get(&address) {
            Some(value) if is_it(value) => value.clone(),
            _ => {
                let value = fresh();
                self.values.insert(address, value.clone());
                value
            }
        }
    }
}

/// An odd constant whose product spreads an address's bits (Fibonacci hashing).
const SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;
/// Brings the product's well-mixed high bits down to where the table indexes.
const INDEX_BITS: u32 = 26;

/// Hashes one address with a multiply: alignment leaves its low bits zero,
/// which the default hasher's cost would only shuffle.
#[derive(Default)]
pub(crate) struct AddressHasher(u64);

impl Hasher for AddressHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(SPREAD);
        }
    }

    fn write_usize(&mut self, address: usize) {
        self.0 = (address as u64).wrapping_mul(SPREAD);
    }

    fn finish(&self) -> u64 {
        self.0.rotate_left(INDEX_BITS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_literal_is_built_once_and_rebuilt_when_its_address_changes_hands() {
        let mut pool = Literals::default();
        let builds = Cell::new(0);
        let mut text = |address: usize, text: &'static str| {
            pool.shared(
                address,
                || {
                    builds.set(builds.get() + 1);
                    Value::str(text)
                },
                |pooled| matches!(pooled, Value::Str(s) if s.as_str() == text),
            )
        };
        assert!(matches!(text(8, "wow"), Value::Str(s) if s.as_str() == "wow"));
        text(8, "wow");
        text(16, "such");
        assert_eq!(builds.get(), 2, "a hit shares the pooled value");
        assert!(matches!(text(8, "much"), Value::Str(s) if s.as_str() == "much"));
        assert_eq!(
            builds.get(),
            3,
            "another literal at a reused address rebuilds"
        );
    }
}
