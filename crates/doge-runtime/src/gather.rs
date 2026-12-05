//! What a comprehension builds, an item at a time: a Set or a Dict, whose
//! items must be key types. A List comprehension gathers into a plain `Vec`.

use crate::error::DogeResult;
use crate::ordered_map::{KeySet, OrderedMap};
use crate::value::{Key, Value};

/// A Set comprehension's elements: a repeated one is kept once, where it first
/// appeared.
#[derive(Default)]
pub struct GatherSet(KeySet);

impl GatherSet {
    /// An element that is not a key type is a catchable `TypeError`.
    pub fn add(&mut self, item: Value) -> DogeResult<()> {
        self.0.insert(Key::of(&item)?, ());
        Ok(())
    }

    pub fn finish(self) -> Value {
        Value::set(self.0)
    }
}

/// A Dict comprehension's entries: a repeated key keeps its first position and
/// takes the last value.
#[derive(Default)]
pub struct GatherDict(OrderedMap);

impl GatherDict {
    /// A key that is not a key type is a catchable `TypeError`.
    pub fn add(&mut self, key: Value, value: Value) -> DogeResult<()> {
        self.0.insert(Key::of(&key)?, value);
        Ok(())
    }

    pub fn finish(self) -> Value {
        Value::dict(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dict_keeps_the_first_position_and_the_last_value() {
        let mut dict = GatherDict::default();
        for (key, value) in [("a", 1), ("b", 2), ("a", 3)] {
            dict.add(Value::str(key), Value::int(value)).unwrap();
        }
        assert_eq!(dict.finish().to_string(), "{\"a\": 3, \"b\": 2}");
    }

    #[test]
    fn a_set_keeps_each_element_once_and_rejects_a_float() {
        let mut set = GatherSet::default();
        for n in [2, 1, 2] {
            set.add(Value::int(n)).unwrap();
        }
        assert!(set.add(Value::Float(1.5)).is_err());
        assert_eq!(set.finish().to_string(), "{2, 1}");
    }
}
