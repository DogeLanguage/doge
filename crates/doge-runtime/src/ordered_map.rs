//! The insertion-ordered map behind Dict: entries in order plus a hash index, so
//! lookup, insert, and remove are constant time on average. A removed entry
//! leaves a hole that iteration skips; holes are swept out once they make up
//! half the entries, which keeps removal constant time amortized and order intact.

use std::collections::HashMap;

use crate::value::{Contents, Str, Value};

#[derive(Default)]
pub struct OrderedMap {
    entries: Vec<Option<(Str, Value)>>,
    index: HashMap<Str, usize>,
}

impl OrderedMap {
    pub fn new() -> Self {
        OrderedMap::default()
    }

    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        let at = *self.index.get(key)?;
        self.entries.get(at)?.as_ref().map(|(_, value)| value)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        let at = *self.index.get(key)?;
        self.entries.get_mut(at)?.as_mut().map(|(_, value)| value)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    /// An existing key keeps its original position; only its value is replaced.
    pub fn insert(&mut self, key: impl Into<Str>, value: Value) {
        let key = key.into();
        if let Some(slot) = self.get_mut(&key) {
            *slot = value;
            return;
        }
        self.index.insert(key.clone(), self.entries.len());
        self.entries.push(Some((key, value)));
    }

    pub fn remove(&mut self, key: &str) -> Option<Value> {
        let at = self.index.remove(key)?;
        let (_, value) = self.entries.get_mut(at)?.take()?;
        if self.entries.len() > self.index.len().saturating_mul(2) {
            self.sweep();
        }
        Some(value)
    }

    fn sweep(&mut self) {
        self.entries.retain(Option::is_some);
        for (at, (key, _)) in self.entries.iter().flatten().enumerate() {
            if let Some(slot) = self.index.get_mut(key.as_str()) {
                *slot = at;
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }

    /// The first entry at or after position `slot`, with its position, so a walk
    /// can resume without holding a borrow.
    pub(crate) fn next_entry(&self, slot: usize) -> Option<(usize, &Str, &Value)> {
        self.entries
            .iter()
            .enumerate()
            .skip(slot)
            .find_map(|(at, entry)| entry.as_ref().map(|(k, v)| (at, k, v)))
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&Str, &Value)> {
        self.entries
            .iter()
            .flatten()
            .map(|(key, value)| (key, value))
    }
}

impl Contents for OrderedMap {
    fn drain_into(&mut self, out: &mut Vec<Value>) {
        self.index.clear();
        out.extend(self.entries.drain(..).flatten().map(|(_, value)| value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(m: &OrderedMap) -> Vec<&str> {
        m.iter().map(|(k, _)| k.as_str()).collect()
    }

    #[test]
    fn insertion_order_is_preserved() {
        let mut m = OrderedMap::new();
        m.insert("b", Value::int(1));
        m.insert("a", Value::int(2));
        m.insert("c", Value::int(3));
        assert_eq!(keys(&m), ["b", "a", "c"]);
    }

    #[test]
    fn reinsert_keeps_position_but_updates_value() {
        let mut m = OrderedMap::new();
        m.insert("x", Value::int(1));
        m.insert("y", Value::int(2));
        m.insert("x", Value::int(9));
        assert_eq!(m.len(), 2);
        let entries: Vec<String> = m.iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(entries, ["x=9", "y=2"]);
    }

    #[test]
    fn remove_preserves_remaining_order() {
        let mut m = OrderedMap::new();
        m.insert("a", Value::int(1));
        m.insert("b", Value::int(2));
        m.insert("c", Value::int(3));
        assert!(m
            .remove("b")
            .is_some_and(|v| crate::ops::values_equal(&v, &Value::int(2))));
        assert!(m.remove("z").is_none());
        assert_eq!(keys(&m), ["a", "c"]);
    }

    #[test]
    fn removing_most_entries_sweeps_holes_and_keeps_lookups_right() {
        let mut m = OrderedMap::new();
        for i in 0..100 {
            m.insert(format!("k{i}"), Value::int(i));
        }
        for i in (0..100).filter(|i| i % 10 != 0) {
            assert!(m.remove(&format!("k{i}")).is_some());
        }
        assert!(m.entries.len() < 20);
        assert_eq!(
            keys(&m),
            ["k0", "k10", "k20", "k30", "k40", "k50", "k60", "k70", "k80", "k90"]
        );
        assert_eq!(m.get("k70").map(Value::to_string).as_deref(), Some("70"));
        m.insert("k5", Value::int(5));
        assert_eq!(keys(&m).last(), Some(&"k5"));
    }

    #[test]
    fn get_and_contains_and_clear() {
        let mut m = OrderedMap::new();
        m.insert("k", Value::str("v"));
        assert!(m.contains_key("k"));
        assert!(matches!(m.get("k"), Some(Value::Str(s)) if s == "v"));
        assert!(m.get("nope").is_none());
        m.clear();
        assert!(m.is_empty());
    }
}
