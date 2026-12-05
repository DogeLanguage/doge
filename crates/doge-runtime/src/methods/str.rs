use super::{found_at, BuiltinMethod};
use crate::args::{index_arg, needs, search_start, str_arg, take, take_opt};
use crate::codec;
use crate::error::{DogeError, DogeResult};
use crate::value::{Str, Value};

/// Kept in step with the `match` below by a unit test.
pub(super) const STR_METHODS: &[BuiltinMethod] = methods![
    split(; sep),
    lines(),
    trim(),
    trim_start(),
    trim_end(),
    starts_with(prefix),
    ends_with(suffix),
    index_of(sub; start),
    count(sub),
    replace(old, new),
    upper(),
    lower(),
    pad_start(width; fill),
    pad_end(width; fill),
    center(width; fill),
    code(),
    is_digit(),
    is_alpha(),
    is_alnum(),
    is_space(),
    is_upper(),
    is_lower(),
    from_b64(),
    from_b64url(),
    from_hex(),
];

/// Offsets and widths count characters, like indexing. Invalid base64 or hex
/// text is a catchable `ValueError`.
pub(super) fn str_method(text: &Str, name: &str, args: Vec<Value>) -> DogeResult {
    let label = format!("Str.{name}");
    match name {
        "split" => {
            let ([], sep) = take_opt("Str", name, args)?;
            match sep {
                None => Ok(pieces(text.split_whitespace())),
                Some(sep) => split(text, str_arg(&label, &sep)?),
            }
        }
        "lines" => {
            let [] = take("Str", name, args)?;
            Ok(pieces(text.lines()))
        }
        "trim" | "trim_start" | "trim_end" => {
            let [] = take("Str", name, args)?;
            Ok(Value::str(match name {
                "trim_start" => text.trim_start(),
                "trim_end" => text.trim_end(),
                _ => text.trim(),
            }))
        }
        "starts_with" | "ends_with" => {
            let [affix] = take("Str", name, args)?;
            let affix = str_arg(&label, &affix)?;
            Ok(Value::Bool(if name == "starts_with" {
                text.starts_with(affix)
            } else {
                text.ends_with(affix)
            }))
        }
        "index_of" => {
            let ([sub], start) = take_opt("Str", name, args)?;
            let sub = str_arg(&label, &sub)?;
            let start = search_start(&label, start.as_ref(), text.char_len())?;
            Ok(found_at(char_index_of(text, sub, start)))
        }
        "count" => {
            let [sub] = take("Str", name, args)?;
            let sub = str_arg(&label, &sub)?;
            if sub.is_empty() {
                return Err(DogeError::value_error("cannot count an empty Str"));
            }
            Ok(Value::int(text.matches(sub).count()))
        }
        "replace" => {
            let [old, new] = take("Str", name, args)?;
            replace(text, str_arg(&label, &old)?, str_arg(&label, &new)?)
        }
        "upper" => {
            let [] = take("Str", name, args)?;
            Ok(Value::str(text.to_uppercase()))
        }
        "lower" => {
            let [] = take("Str", name, args)?;
            Ok(Value::str(text.to_lowercase()))
        }
        "pad_start" | "pad_end" | "center" => {
            let ([width], fill) = take_opt("Str", name, args)?;
            let width = index_arg(&label, "an Int width", &width)?;
            let fill = match fill {
                Some(fill) => one_char(&label, &fill)?,
                None => ' ',
            };
            pad(text, name, width, fill)
        }
        "code" => {
            let [] = take("Str", name, args)?;
            match sole_char(text) {
                Some(c) => Ok(Value::int(u32::from(c))),
                None => Err(DogeError::value_error(format!(
                    "Str.code needs a one-character Str, got {}",
                    characters(text.char_len())
                ))
                .with_hint("take one character first: s[0].code()")),
            }
        }
        "is_digit" => every_char(name, args, text, |c| c.is_ascii_digit()),
        "is_alpha" => every_char(name, args, text, char::is_alphabetic),
        "is_alnum" => every_char(name, args, text, char::is_alphanumeric),
        "is_space" => every_char(name, args, text, char::is_whitespace),
        "is_upper" => every_char(name, args, text, char::is_uppercase),
        "is_lower" => every_char(name, args, text, char::is_lowercase),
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
        "join" => Err(
            DogeError::attr_error("a Str has no method join").with_hint(format!(
                "join is a List method: call it on the List, as parts.join({})",
                Value::Str(text.clone()).repr()
            )),
        ),
        _ => Err(DogeError::attr_error(format!("a Str has no method {name}"))),
    }
}

fn pieces<'a>(parts: impl Iterator<Item = &'a str>) -> Value {
    Value::list(parts.map(Value::str).collect())
}

/// Every piece between two `sep`s, empty ones kept. An empty `sep` is a
/// catchable `ValueError`.
pub(crate) fn split(text: &str, sep: &str) -> DogeResult {
    if sep.is_empty() {
        return Err(DogeError::value_error("cannot split on an empty Str"));
    }
    Ok(pieces(text.split(sep)))
}

/// An empty `old` is a catchable `ValueError`.
pub(crate) fn replace(text: &str, old: &str, new: &str) -> DogeResult {
    if old.is_empty() {
        return Err(DogeError::value_error("cannot replace an empty Str"));
    }
    Ok(Value::str(text.replace(old, new)))
}

/// The character offset of the first `sub` at or after character `start`. An
/// empty `sub` is found at `start` itself unless `start` is past the end.
pub(crate) fn char_index_of(text: &Str, sub: &str, start: usize) -> Option<usize> {
    let rest = text.get(text.byte_offset(start)?..)?;
    let at = rest.find(sub)?;
    let skipped = rest.get(..at)?.chars().count();
    Some(start.saturating_add(skipped))
}

/// `label` needs every item of `items` to be a Str.
pub(crate) fn join(label: &str, items: &[Value], sep: &str) -> DogeResult {
    let mut out = String::new();
    for (at, item) in items.iter().enumerate() {
        let Value::Str(piece) = item else {
            return Err(DogeError::type_error(format!(
                "{label} needs every item to be a Str, but the item at index {at} is {}",
                item.describe()
            ))
            .with_hint("turn each item into a Str first, with str(item)"));
        };
        if at > 0 {
            out.push_str(sep);
        }
        out.push_str(piece);
    }
    Ok(Value::str(out))
}

fn sole_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

fn characters(n: usize) -> String {
    match n {
        1 => "1 character".to_string(),
        _ => format!("{n} characters"),
    }
}

fn one_char(label: &str, fill: &Value) -> DogeResult<char> {
    let Value::Str(text) = fill else {
        return Err(needs(label, "a one-character Str fill", fill));
    };
    sole_char(text).ok_or_else(|| {
        DogeError::value_error(format!(
            "{label} needs a one-character fill, got {}",
            characters(text.char_len())
        ))
    })
}

/// `text` widened to `width` characters with `fill`: before it (`pad_start`),
/// after it (`pad_end`), or around it with the odd one after (`center`). A Str
/// already that wide comes back unchanged.
fn pad(text: &Str, method: &str, width: i64, fill: char) -> DogeResult {
    let wanted = usize::try_from(width).unwrap_or(0);
    let missing = wanted.saturating_sub(text.char_len());
    if missing == 0 {
        return Ok(Value::Str(text.clone()));
    }
    let before = match method {
        "pad_start" => missing,
        "pad_end" => 0,
        _ => missing / 2,
    };
    let too_large = || {
        DogeError::overflow(format!(
            "Str.{method} cannot make a Str {width} characters wide: it would not fit in memory"
        ))
    };
    let total = missing
        .checked_mul(fill.len_utf8())
        .and_then(|padding| padding.checked_add(text.len()))
        .ok_or_else(too_large)?;
    let mut out = String::new();
    out.try_reserve_exact(total).map_err(|_| too_large())?;
    out.extend(std::iter::repeat_n(fill, before));
    out.push_str(text);
    out.extend(std::iter::repeat_n(fill, missing.saturating_sub(before)));
    Ok(Value::str(out))
}

/// `true` when `text` is not empty and every character passes `test`.
fn every_char(name: &str, args: Vec<Value>, text: &str, test: impl Fn(char) -> bool) -> DogeResult {
    let [] = take("Str", name, args)?;
    Ok(Value::Bool(!text.is_empty() && text.chars().all(test)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn on(text: &str, name: &str, args: Vec<Value>) -> DogeResult {
        str_method(&Str::from(text), name, args)
    }

    fn s(text: &str) -> Value {
        Value::str(text)
    }

    fn shown(v: DogeResult) -> String {
        v.unwrap().to_string()
    }

    fn kind(v: DogeResult) -> ErrorKind {
        v.unwrap_err().kind
    }

    #[test]
    fn split_on_whitespace_drops_the_ends_and_on_a_sep_keeps_empties() {
        assert_eq!(
            shown(on("  much \t wow\n doge ", "split", vec![])),
            r#"["much", "wow", "doge"]"#
        );
        assert_eq!(shown(on("   ", "split", vec![])), "[]");
        assert_eq!(
            shown(on("a,,b", "split", vec![s(",")])),
            r#"["a", "", "b"]"#
        );
        assert_eq!(kind(on("a", "split", vec![s("")])), ErrorKind::ValueError);
        assert_eq!(
            kind(on("a", "split", vec![Value::int(1)])),
            ErrorKind::TypeError
        );
    }

    #[test]
    fn lines_split_on_both_endings_without_a_last_empty_line() {
        assert_eq!(
            shown(on("a\r\nb\nc\n", "lines", vec![])),
            r#"["a", "b", "c"]"#
        );
        assert_eq!(shown(on("a\n\nb", "lines", vec![])), r#"["a", "", "b"]"#);
        assert_eq!(shown(on("", "lines", vec![])), "[]");
    }

    #[test]
    fn trims_and_affixes() {
        assert_eq!(shown(on(" hi ", "trim", vec![])), "hi");
        assert_eq!(shown(on(" hi ", "trim_start", vec![])), "hi ");
        assert_eq!(shown(on(" hi ", "trim_end", vec![])), " hi");
        assert_eq!(shown(on("kabosu", "starts_with", vec![s("kab")])), "true");
        assert_eq!(shown(on("kabosu", "ends_with", vec![s("kab")])), "false");
        assert_eq!(shown(on("kabosu", "ends_with", vec![s("")])), "true");
    }

    #[test]
    fn index_of_counts_characters_and_gives_none_when_absent() {
        assert_eq!(shown(on("héllo wörld", "index_of", vec![s("w")])), "6");
        assert_eq!(shown(on("much wow", "index_of", vec![s("bork")])), "none");
        assert_eq!(
            shown(on("wow wow", "index_of", vec![s("wow"), Value::int(1)])),
            "4"
        );
        assert_eq!(
            shown(on("wow wow", "index_of", vec![s("wow"), Value::int(-3)])),
            "4"
        );
        assert_eq!(
            shown(on("wow", "index_of", vec![s("w"), Value::int(-99)])),
            "0"
        );
        assert_eq!(shown(on("ab", "index_of", vec![s(""), Value::int(2)])), "2");
        assert_eq!(
            shown(on("ab", "index_of", vec![s(""), Value::int(3)])),
            "none"
        );
        assert_eq!(
            kind(on("ab", "index_of", vec![s("a"), s("0")])),
            ErrorKind::TypeError
        );
    }

    #[test]
    fn count_and_replace_reject_an_empty_needle() {
        assert_eq!(shown(on("aaaa", "count", vec![s("aa")])), "2");
        assert_eq!(kind(on("a", "count", vec![s("")])), ErrorKind::ValueError);
        assert_eq!(shown(on("a-b-c", "replace", vec![s("-"), s("_")])), "a_b_c");
        assert_eq!(
            kind(on("a", "replace", vec![s(""), s("x")])),
            ErrorKind::ValueError
        );
    }

    #[test]
    fn case_follows_unicode() {
        assert_eq!(shown(on("straße", "upper", vec![])), "STRASSE");
        assert_eq!(shown(on("WÖW", "lower", vec![])), "wöw");
    }

    #[test]
    fn padding_counts_characters_and_puts_the_odd_one_after() {
        assert_eq!(
            shown(on("7", "pad_start", vec![Value::int(3), s("0")])),
            "007"
        );
        assert_eq!(shown(on("é", "pad_end", vec![Value::int(3)])), "é  ");
        assert_eq!(
            shown(on("ab", "center", vec![Value::int(5), s("*")])),
            "*ab**"
        );
        assert_eq!(shown(on("wow", "center", vec![Value::int(-1)])), "wow");
        assert_eq!(
            kind(on("a", "pad_start", vec![Value::int(3), s("ab")])),
            ErrorKind::ValueError
        );
        assert_eq!(
            kind(on("a", "pad_start", vec![Value::int(3), Value::int(0)])),
            ErrorKind::TypeError
        );
        assert_eq!(
            kind(on("a", "pad_start", vec![Value::int(i64::MAX), s("é")])),
            ErrorKind::Overflow
        );
    }

    #[test]
    fn code_needs_exactly_one_character() {
        assert_eq!(shown(on("A", "code", vec![])), "65");
        assert_eq!(shown(on("é", "code", vec![])), "233");
        let err = on("abc", "code", vec![]).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(
            err.message,
            "Str.code needs a one-character Str, got 3 characters"
        );
        assert_eq!(kind(on("", "code", vec![])), ErrorKind::ValueError);
    }

    #[test]
    fn classes_need_a_non_empty_str_whose_every_character_qualifies() {
        assert_eq!(shown(on("2024", "is_digit", vec![])), "true");
        assert_eq!(shown(on("٣", "is_digit", vec![])), "false");
        assert_eq!(shown(on("", "is_digit", vec![])), "false");
        assert_eq!(shown(on("dögé", "is_alpha", vec![])), "true");
        assert_eq!(shown(on("doge1", "is_alnum", vec![])), "true");
        assert_eq!(shown(on(" \t\n", "is_space", vec![])), "true");
        assert_eq!(shown(on("WOW", "is_upper", vec![])), "true");
        assert_eq!(shown(on("WOW!", "is_upper", vec![])), "false");
        assert_eq!(shown(on("wow", "is_lower", vec![])), "true");
    }

    #[test]
    fn join_names_the_first_item_that_is_not_a_str() {
        let parts = [s("much"), s("wow")];
        assert_eq!(shown(join("List.join", &parts, " ")), "much wow");
        let err = join("List.join", &[s("a"), Value::int(1)], ", ").unwrap_err();
        assert_eq!(err.kind, ErrorKind::TypeError);
        assert_eq!(
            err.message,
            "List.join needs every item to be a Str, but the item at index 1 is an Int"
        );
    }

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
