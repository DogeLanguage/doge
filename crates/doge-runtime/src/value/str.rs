//! The `Str` payload: shared text that knows its character count, so `len` is
//! constant time. An all-ASCII string indexes and slices by byte offset; other
//! text keeps a table of every 64th character's byte offset, built
//! on first use, so finding a character never walks more than that many.

use std::borrow::{Borrow, Cow};
use std::cell::OnceCell;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::rc::Rc;

#[derive(Clone)]
pub struct Str(Rc<StrData>);

struct StrData {
    text: String,
    chars: usize,
    marks: OnceCell<Box<[usize]>>,
}

/// Characters between two marks: a lookup walks at most this many, and the
/// table costs one offset per this many characters.
const MARK_EVERY: usize = 64;

thread_local! {
    /// Every one-character ASCII string, so indexing or looping over ASCII text
    /// never allocates.
    static ASCII: Vec<Str> = (0..=127u8).map(|b| Str::owned(char::from(b).to_string())).collect();
}

impl StrData {
    fn new(text: String, chars: usize) -> StrData {
        StrData {
            text,
            chars,
            marks: OnceCell::new(),
        }
    }
}

impl Str {
    fn owned(text: String) -> Str {
        let chars = count_chars(&text);
        Str(Rc::new(StrData::new(text, chars)))
    }

    pub fn as_str(&self) -> &str {
        &self.0.text
    }

    /// Characters, not bytes.
    pub fn char_len(&self) -> usize {
        self.0.chars
    }

    /// Every character is one byte, so character `i` starts at byte `i`.
    pub fn is_ascii(&self) -> bool {
        self.0.chars == self.0.text.len()
    }

    pub fn ptr_eq(&self, other: &Str) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    /// Appends in place when nothing else shares this string, otherwise builds a
    /// new one; either way only `self` sees the change.
    pub fn push_str(&mut self, tail: &str) {
        match Rc::get_mut(&mut self.0) {
            Some(data) => {
                data.text.push_str(tail);
                data.chars = data.chars.saturating_add(count_chars(tail));
                data.marks.take();
            }
            None => {
                let text = [self.0.text.as_str(), tail].concat();
                let chars = self.0.chars.saturating_add(count_chars(tail));
                *self = Str(Rc::new(StrData::new(text, chars)));
            }
        }
    }

    /// The byte offset where character `i` starts, the text's byte length for
    /// `i` equal to [`Str::char_len`], and `None` past that.
    pub fn byte_offset(&self, i: usize) -> Option<usize> {
        let data = &*self.0;
        if i >= data.chars {
            return (i == data.chars).then_some(data.text.len());
        }
        if self.is_ascii() {
            return Some(i);
        }
        let (base, skip) = if data.chars <= MARK_EVERY {
            (0, i)
        } else {
            let marks = data.marks.get_or_init(|| {
                data.text
                    .char_indices()
                    .step_by(MARK_EVERY)
                    .map(|(at, _)| at)
                    .collect()
            });
            (*marks.get(i / MARK_EVERY)?, i % MARK_EVERY)
        };
        let (at, _) = data.text.get(base..)?.char_indices().nth(skip)?;
        base.checked_add(at)
    }

    /// The character at index `i`, or `None` from [`Str::char_len`] on.
    pub fn char_at(&self, i: usize) -> Option<Str> {
        if self.is_ascii() {
            return self
                .0
                .text
                .as_bytes()
                .get(i)
                .map(|&b| Str::from(char::from(b)));
        }
        let at = self.byte_offset(i)?;
        self.0.text.get(at..)?.chars().next().map(Str::from)
    }
}

fn count_chars(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.chars().count()
    }
}

impl Default for Str {
    fn default() -> Str {
        Str::from("")
    }
}

impl From<char> for Str {
    fn from(c: char) -> Str {
        if c.is_ascii() {
            let shared = ASCII.try_with(|table| table.get(c as usize).cloned());
            if let Ok(Some(shared)) = shared {
                return shared;
            }
        }
        Str::owned(c.to_string())
    }
}

impl From<String> for Str {
    fn from(text: String) -> Str {
        Str::owned(text)
    }
}

impl From<&str> for Str {
    fn from(text: &str) -> Str {
        Str::owned(text.to_string())
    }
}

impl From<&String> for Str {
    fn from(text: &String) -> Str {
        Str::from(text.as_str())
    }
}

impl From<&&str> for Str {
    fn from(text: &&str) -> Str {
        Str::from(*text)
    }
}

impl From<Box<str>> for Str {
    fn from(text: Box<str>) -> Str {
        Str::owned(text.into_string())
    }
}

impl From<Cow<'_, str>> for Str {
    fn from(text: Cow<'_, str>) -> Str {
        Str::owned(text.into_owned())
    }
}

impl From<&Rc<str>> for Str {
    fn from(text: &Rc<str>) -> Str {
        Str::from(&**text)
    }
}

impl From<&Str> for Str {
    fn from(text: &Str) -> Str {
        text.clone()
    }
}

impl Deref for Str {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0.text
    }
}

impl AsRef<str> for Str {
    fn as_ref(&self) -> &str {
        &self.0.text
    }
}

impl Borrow<str> for Str {
    fn borrow(&self) -> &str {
        &self.0.text
    }
}

impl PartialEq for Str {
    fn eq(&self, other: &Str) -> bool {
        self.ptr_eq(other) || self.0.text == other.0.text
    }
}

impl Eq for Str {}

impl PartialEq<str> for Str {
    fn eq(&self, other: &str) -> bool {
        self.0.text == other
    }
}

impl PartialEq<&str> for Str {
    fn eq(&self, other: &&str) -> bool {
        self.0.text == *other
    }
}

/// Hashes exactly as the `str` it holds, so a map keyed by `Str` finds a `&str`.
impl Hash for Str {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.text.hash(state);
    }
}

impl PartialOrd for Str {
    fn partial_cmp(&self, other: &Str) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Str {
    fn cmp(&self, other: &Str) -> std::cmp::Ordering {
        self.0.text.cmp(&other.0.text)
    }
}

impl fmt::Display for Str {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.text)
    }
}

impl fmt::Debug for Str {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0.text, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_characters_and_knows_ascii() {
        let ascii = Str::from("doge");
        assert_eq!((ascii.char_len(), ascii.is_ascii()), (4, true));
        let accented = Str::from("héllo");
        assert_eq!((accented.char_len(), accented.is_ascii()), (5, false));
        assert_eq!(accented.char_at(1).unwrap().as_str(), "é");
        assert_eq!(ascii.char_at(3).unwrap().as_str(), "e");
    }

    #[test]
    fn push_str_appends_in_place_only_when_unshared() {
        let mut text = Str::from("wow");
        let before = Rc::as_ptr(&text.0);
        text.push_str(" é");
        assert_eq!((text.as_str(), text.char_len()), ("wow é", 5));
        assert_eq!(Rc::as_ptr(&text.0), before);
        let shared = text.clone();
        text.push_str("!");
        assert_eq!((shared.as_str(), text.as_str()), ("wow é", "wow é!"));
    }

    #[test]
    fn ascii_characters_are_shared() {
        assert!(Str::from('a').ptr_eq(&Str::from('a')));
        assert!(!Str::from('é').ptr_eq(&Str::from('é')));
    }

    #[test]
    fn byte_offsets_of_long_text_match_a_walk_and_follow_appends() {
        let mut text = Str::from("é".to_string() + &"aé🐕".repeat(100));
        for _ in 0..2 {
            let walk: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
            for (i, at) in walk.iter().enumerate() {
                assert_eq!(text.byte_offset(i), Some(*at));
            }
            assert_eq!(text.byte_offset(walk.len()), Some(text.len()));
            assert_eq!(text.byte_offset(walk.len() + 1), None);
            let last = text.chars().last().unwrap().to_string();
            assert_eq!(text.char_at(walk.len() - 1).unwrap().as_str(), last);
            text.push_str("ü!");
        }
    }
}
