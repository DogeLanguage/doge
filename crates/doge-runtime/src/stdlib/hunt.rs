//! Members return matched substrings, never byte offsets, so byte indexing
//! never leaks to the user. The `regex` crate's linear-time engine cannot blow up
//! on a pathological pattern.

use std::cell::RefCell;
use std::collections::HashMap;

use regex::Regex;
use regex_syntax::ast::ErrorKind as Syntax;
use regex_syntax::hir::ErrorKind as Meaning;

use crate::args::str_arg;
use crate::error::{DogeError, DogeResult};
use crate::value::Value;

/// How many compiled patterns each thread keeps: a loop over a few patterns
/// compiles each once, and a script cycling through more only recompiles.
const CACHE_CAPACITY: usize = 128;

/// Compiled patterns by source, each with the tick of its last use, so the least
/// recently used one goes when the cache is full.
#[derive(Default)]
struct PatternCache {
    patterns: HashMap<String, (Regex, u64)>,
    tick: u64,
}

impl PatternCache {
    fn get(&mut self, pat: &str) -> Option<Regex> {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        self.patterns.get_mut(pat).map(|(re, used)| {
            *used = tick;
            re.clone()
        })
    }

    fn insert(&mut self, pat: &str, re: Regex) {
        if self.patterns.len() >= CACHE_CAPACITY {
            let oldest = self
                .patterns
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                self.patterns.remove(&oldest);
            }
        }
        self.patterns.insert(pat.to_string(), (re, self.tick));
    }
}

thread_local! {
    static CACHE: RefCell<PatternCache> = RefCell::new(PatternCache::default());
}

fn compile(fname: &str, pat: &Value) -> Result<Regex, DogeError> {
    let label = format!("hunt.{fname}");
    let pat = str_arg(&label, pat)?;
    if let Some(re) = CACHE.with(|cache| cache.borrow_mut().get(pat)) {
        return Ok(re);
    }
    let re = Regex::new(pat).map_err(|_| invalid_pattern(&label, pat))?;
    CACHE.with(|cache| cache.borrow_mut().insert(pat, re.clone()));
    Ok(re)
}

/// The engine's own report is ASCII art in its own words, so the pattern is
/// re-read with the parser alone to name the problem and where it starts.
fn invalid_pattern(label: &str, pat: &str) -> DogeError {
    let ((what, fix), offset) = match regex_syntax::Parser::new().parse(pat) {
        Err(regex_syntax::Error::Parse(err)) => {
            (syntax_problem(err.kind()), err.span().start.offset)
        }
        Err(regex_syntax::Error::Translate(err)) => {
            (meaning_problem(err.kind()), err.span().start.offset)
        }
        _ => {
            return DogeError::value_error(format!(
                "{label}: the pattern \"{pat}\" is too big to compile: its repetitions expand past the size limit"
            ))
            .with_hint("use smaller repetition counts")
        }
    };
    let at = pat
        .get(..offset)
        .map_or(0, |before| before.chars().count())
        .saturating_add(1);
    DogeError::value_error(format!(
        "{label}: the pattern \"{pat}\" is not valid: {what} at character {at}"
    ))
    .with_hint(fix)
}

type Problem = (&'static str, &'static str);

fn syntax_problem(kind: &Syntax) -> Problem {
    match kind {
        Syntax::GroupUnclosed => ("a group opened with ( is never closed", "add the missing )"),
        Syntax::GroupUnopened => (
            "a ) closes no group",
            "remove it, or write \\) to match a literal )",
        ),
        Syntax::ClassUnclosed => (
            "a character class opened with [ is never closed",
            "add the missing ], or write \\[ to match a literal [",
        ),
        Syntax::RepetitionMissing => (
            "a repetition (*, +, ? or {n}) has nothing before it to repeat",
            "put what to repeat in front of it, or write a \\ before it to match it literally",
        ),
        Syntax::RepetitionCountInvalid => (
            "a {min,max} repetition has min larger than max",
            "swap the two numbers",
        ),
        Syntax::RepetitionCountUnclosed | Syntax::SpecialWordOrRepetitionUnexpectedEof => (
            "a { repetition is never closed",
            "add the missing }, or write \\{ to match a literal {",
        ),
        Syntax::RepetitionCountDecimalEmpty | Syntax::DecimalEmpty | Syntax::DecimalInvalid => (
            "a { repetition needs a count that fits",
            "write it like {3}, {2,5} or {2,}",
        ),
        Syntax::EscapeUnexpectedEof => (
            "the pattern ends in a lone \\",
            "write \\\\ to match a backslash",
        ),
        Syntax::EscapeUnrecognized | Syntax::ClassEscapeInvalid => (
            "this \\ escape is not one the pattern syntax knows",
            "drop the \\, or write \\\\ to match a backslash",
        ),
        Syntax::EscapeHexEmpty | Syntax::EscapeHexInvalid | Syntax::EscapeHexInvalidDigit => (
            "a \\x, \\u or \\U escape needs hex digits",
            "write it like \\x41 or \\x{1F600}",
        ),
        Syntax::ClassRangeInvalid => (
            "a character range runs backwards",
            "put the smaller character first, like a-z",
        ),
        Syntax::ClassRangeLiteral => (
            "a character range needs one plain character on each side of the -",
            "write the range like a-z, or put the - first or last to match a literal -",
        ),
        Syntax::GroupNameDuplicate { .. } => (
            "two groups have the same name",
            "give each named group its own name",
        ),
        Syntax::GroupNameEmpty | Syntax::GroupNameInvalid | Syntax::GroupNameUnexpectedEof => (
            "a group name is empty, unclosed, or holds a character a name cannot",
            "write a named group like (?P<year>[0-9]+), its name made of letters, digits and _",
        ),
        Syntax::FlagDanglingNegation
        | Syntax::FlagDuplicate { .. }
        | Syntax::FlagRepeatedNegation { .. }
        | Syntax::FlagUnexpectedEof
        | Syntax::FlagUnrecognized => (
            "a (?flags) group is malformed",
            "use the flags i, m, s, U, u, x or R, like (?i)doge",
        ),
        Syntax::UnsupportedBackreference => (
            "a backreference like \\1 is not supported, which keeps matching linear-time",
            "capture the text with hunt.groups and compare the groups yourself",
        ),
        Syntax::UnsupportedLookAround => (
            "look-around like (?=...) or (?<=...) is not supported, which keeps matching linear-time",
            "match the surrounding text too and keep the part you need with a group",
        ),
        Syntax::SpecialWordBoundaryUnclosed | Syntax::SpecialWordBoundaryUnrecognized => (
            "a \\b{...} word boundary is malformed",
            "use \\b{start}, \\b{end}, \\b{start-half} or \\b{end-half}",
        ),
        Syntax::UnicodeClassInvalid => (
            "a \\p{...} class is malformed",
            "write it like \\pL or \\p{Greek}",
        ),
        Syntax::NestLimitExceeded(_) => (
            "the pattern nests groups and repetitions too deeply",
            "flatten the pattern",
        ),
        Syntax::CaptureLimitExceeded => (
            "the pattern has too many groups",
            "turn groups you do not read into (?:...) groups",
        ),
        _ => (
            "this part of the pattern is malformed",
            "check the pattern syntax in the hunt docs",
        ),
    }
}

fn meaning_problem(kind: &Meaning) -> Problem {
    match kind {
        Meaning::UnicodePropertyNotFound
        | Meaning::UnicodePropertyValueNotFound
        | Meaning::UnicodePerlClassNotFound => (
            "this Unicode class is unknown",
            "use a known one like \\pL, \\p{Greek} or \\p{Lu}",
        ),
        _ => (
            "this part of the pattern is not supported",
            "write it another way",
        ),
    }
}

pub fn hunt_test(pat: &Value, text: &Value) -> DogeResult {
    let re = compile("test", pat)?;
    let text = str_arg("hunt.test", text)?;
    Ok(Value::Bool(re.is_match(text)))
}

pub fn hunt_find(pat: &Value, text: &Value) -> DogeResult {
    let re = compile("find", pat)?;
    let text = str_arg("hunt.find", text)?;
    Ok(match re.find(text) {
        Some(m) => Value::str(m.as_str()),
        None => Value::None,
    })
}

/// Non-overlapping matches, in order.
pub fn hunt_find_all(pat: &Value, text: &Value) -> DogeResult {
    let re = compile("find_all", pat)?;
    let text = str_arg("hunt.find_all", text)?;
    Ok(Value::list(
        re.find_iter(text).map(|m| Value::str(m.as_str())).collect(),
    ))
}

/// Group 0 (the whole match) comes first; a group that did not participate is
/// `none`.
pub fn hunt_groups(pat: &Value, text: &Value) -> DogeResult {
    let re = compile("groups", pat)?;
    let text = str_arg("hunt.groups", text)?;
    Ok(match re.captures(text) {
        Some(caps) => Value::list(
            caps.iter()
                .map(|g| match g {
                    Some(m) => Value::str(m.as_str()),
                    None => Value::None,
                })
                .collect(),
        ),
        None => Value::None,
    })
}

/// `repl` may reference capture groups as `$1`, `$name`, `${1}` or `${name}`,
/// and `$$` is a literal `$`. A reference to a group the pattern does not have
/// is a `ValueError`, never a silently empty insert.
pub fn hunt_replace(pat: &Value, text: &Value, repl: &Value) -> DogeResult {
    let re = compile("replace", pat)?;
    let text = str_arg("hunt.replace", text)?;
    let repl = str_arg("hunt.replace", repl)?;
    for group in group_refs(repl) {
        check_group(&re, group)?;
    }
    Ok(Value::str(re.replace_all(text, repl)))
}

/// Every group `repl` refers to, read the way the regex engine reads them: `$`
/// then the longest run of letters, digits and `_`, or a braced name; a run of
/// digits alone is a group number.
fn group_refs(repl: &str) -> Vec<&str> {
    let mut refs = Vec::new();
    let mut rest = repl;
    while let Some((_, after_dollar)) = rest.split_once('$') {
        rest = after_dollar;
        if let Some(after) = rest.strip_prefix('$') {
            rest = after;
        } else if let Some(braced) = rest.strip_prefix('{') {
            if let Some((name, after)) = braced.split_once('}') {
                refs.push(name);
                rest = after;
            }
        } else {
            let len = rest
                .bytes()
                .take_while(|&b| b.is_ascii_alphanumeric() || b == b'_')
                .count();
            if let Some((name, after)) = rest.split_at_checked(len).filter(|_| len > 0) {
                refs.push(name);
                rest = after;
            }
        }
    }
    refs
}

fn check_group(re: &Regex, group: &str) -> DogeResult<()> {
    let known = match group.parse::<usize>() {
        Ok(index) => index < re.captures_len(),
        Err(_) => re.capture_names().flatten().any(|name| name == group),
    };
    if known {
        return Ok(());
    }
    let digits = group.bytes().take_while(u8::is_ascii_digit).count();
    let (index, rest) = group.split_at_checked(digits).unwrap_or_default();
    let fix = if !rest.is_empty() && index.parse::<usize>().is_ok_and(|i| i < re.captures_len()) {
        format!(
            "to put \"{rest}\" right after group {index}, write ${{{index}}}{rest} (\"$\\{{{index}}}{rest}\" in a Doge string)"
        )
    } else if rest.is_empty() && !index.is_empty() {
        format!(
            "the pattern's groups are $0 to ${}",
            re.captures_len().saturating_sub(1)
        )
    } else if group.is_empty() {
        "put a group number or name inside ${}".to_string()
    } else {
        format!("name a group with (?P<{group}>...), or write $$ for a literal $")
    };
    Err(DogeError::value_error(format!(
        "hunt.replace: the replacement refers to group \"{group}\", but the pattern has no such group"
    ))
    .with_hint(fix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    fn s(v: &str) -> Value {
        Value::str(v)
    }

    #[test]
    fn test_matches_anywhere() {
        assert!(matches!(
            hunt_test(&s("[0-9]+"), &s("order 42")).unwrap(),
            Value::Bool(true)
        ));
        assert!(matches!(
            hunt_test(&s("^woof"), &s("bark")).unwrap(),
            Value::Bool(false)
        ));
    }

    #[test]
    fn find_returns_first_match_or_none() {
        assert!(
            matches!(hunt_find(&s("[0-9]+"), &s("order 42")).unwrap(), Value::Str(m) if &*m == "42")
        );
        assert!(matches!(
            hunt_find(&s("[0-9]+"), &s("no digits")).unwrap(),
            Value::None
        ));
    }

    #[test]
    fn find_all_collects_every_match() {
        match hunt_find_all(&s("[0-9]+"), &s("1 and 22 and 333")).unwrap() {
            Value::List(items) => {
                let items = items.borrow();
                assert_eq!(items.len(), 3);
                assert!(matches!(&items[2], Value::Str(m) if &**m == "333"));
            }
            _ => panic!("expected a list"),
        }
        match hunt_find_all(&s("[0-9]+"), &s("none here")).unwrap() {
            Value::List(items) => assert!(items.borrow().is_empty()),
            _ => panic!("expected a list"),
        }
    }

    #[test]
    fn groups_returns_whole_match_then_captures() {
        match hunt_groups(&s("(\\w+)@(\\w+)"), &s("doge@shibe")).unwrap() {
            Value::List(items) => {
                let items = items.borrow();
                assert_eq!(items.len(), 3);
                assert!(matches!(&items[0], Value::Str(m) if &**m == "doge@shibe"));
                assert!(matches!(&items[1], Value::Str(m) if &**m == "doge"));
                assert!(matches!(&items[2], Value::Str(m) if &**m == "shibe"));
            }
            _ => panic!("expected a list"),
        }
        assert!(matches!(
            hunt_groups(&s("(\\w+)@(\\w+)"), &s("no at sign")).unwrap(),
            Value::None
        ));
    }

    #[test]
    fn groups_non_participating_is_none() {
        match hunt_groups(&s("(a)|(b)"), &s("a")).unwrap() {
            Value::List(items) => {
                let items = items.borrow();
                assert!(matches!(&items[1], Value::Str(m) if &**m == "a"));
                assert!(matches!(&items[2], Value::None));
            }
            _ => panic!("expected a list"),
        }
    }

    #[test]
    fn replace_swaps_every_match_with_backrefs() {
        assert!(matches!(
            hunt_replace(&s("[0-9]+"), &s("a1b22c"), &s("#")).unwrap(),
            Value::Str(m) if &*m == "a#b#c"
        ));
        assert!(matches!(
            hunt_replace(&s("(\\w+)@(\\w+)"), &s("doge@shibe"), &s("$2.$1")).unwrap(),
            Value::Str(m) if &*m == "shibe.doge"
        ));
    }

    #[test]
    fn invalid_pattern_is_a_value_error() {
        assert_eq!(
            hunt_find(&s("["), &s("x")).unwrap_err().kind,
            ErrorKind::ValueError
        );
    }

    fn message(err: DogeError) -> String {
        assert_eq!(err.kind, ErrorKind::ValueError);
        err.message
    }

    fn hint(err: DogeError) -> String {
        assert_eq!(err.kind, ErrorKind::ValueError);
        err.hint().unwrap_or_default().to_string()
    }

    #[test]
    fn a_bad_pattern_names_the_problem_its_position_and_a_fix() {
        let unclosed = hunt_test(&s("ab(cd"), &s("x")).unwrap_err();
        assert_eq!(
            message(unclosed.clone()),
            "hunt.test: the pattern \"ab(cd\" is not valid: a group opened with ( is never closed at character 3"
        );
        assert_eq!(hint(unclosed), "add the missing )");
        let class = hunt_find(&s("é[a"), &s("x")).unwrap_err();
        assert_eq!(
            message(class.clone()),
            "hunt.find: the pattern \"é[a\" is not valid: a character class opened with [ is never closed at character 2"
        );
        assert_eq!(
            hint(class),
            "add the missing ], or write \\[ to match a literal ["
        );
        let lookahead = message(hunt_test(&s("a(?=b)"), &s("x")).unwrap_err());
        assert!(lookahead.contains("look-around"), "{lookahead}");
        let unknown = message(hunt_test(&s("\\p{Doge}"), &s("x")).unwrap_err());
        assert!(
            unknown.contains("Unicode class is unknown at character 1"),
            "{unknown}"
        );
        let huge = hunt_test(&s("a{1000}{1000}"), &s("x")).unwrap_err();
        assert!(
            huge.message.contains("too big to compile"),
            "{}",
            huge.message
        );
        assert_eq!(hint(huge), "use smaller repetition counts");
    }

    #[test]
    fn a_replacement_naming_a_missing_group_is_a_value_error() {
        let glued = hunt_replace(&s("(\\w+)"), &s("doge"), &s("$1x")).unwrap_err();
        assert_eq!(
            message(glued.clone()),
            "hunt.replace: the replacement refers to group \"1x\", but the pattern has no such group"
        );
        assert_eq!(
            hint(glued),
            "to put \"x\" right after group 1, write ${1}x (\"$\\{1}x\" in a Doge string)"
        );
        assert_eq!(
            hint(hunt_replace(&s("(a)"), &s("a"), &s("$2")).unwrap_err()),
            "the pattern's groups are $0 to $1"
        );
        assert_eq!(
            hint(hunt_replace(&s("(a)"), &s("a"), &s("${who}")).unwrap_err()),
            "name a group with (?P<who>...), or write $$ for a literal $"
        );
        assert!(matches!(
            hunt_replace(&s("(\\w+)"), &s("doge"), &s("${1}x $$1 $")).unwrap(),
            Value::Str(m) if &*m == "dogex $1 $"
        ));
        assert!(matches!(
            hunt_replace(&s("(?P<who>\\w+)"), &s("doge"), &s("much $who")).unwrap(),
            Value::Str(m) if &*m == "much doge"
        ));
    }

    #[test]
    fn the_cache_keeps_the_most_recently_used_patterns() {
        let mut cache = PatternCache::default();
        for n in 0..CACHE_CAPACITY {
            let pat = format!("p{n}");
            cache.get(&pat);
            cache.insert(&pat, Regex::new(&pat).unwrap());
        }
        assert!(cache.get("p0").is_some());
        cache.get("new");
        cache.insert("new", Regex::new("new").unwrap());
        assert_eq!(cache.patterns.len(), CACHE_CAPACITY);
        assert!(cache.get("p0").is_some(), "p0 was used last, so it stays");
        assert!(cache.get("p1").is_none(), "p1 was the least recently used");
    }

    #[test]
    fn non_str_argument_is_a_type_error() {
        assert_eq!(
            hunt_test(&Value::int(1), &s("x")).unwrap_err().kind,
            ErrorKind::TypeError
        );
        assert_eq!(
            hunt_find(&s("x"), &Value::int(1)).unwrap_err().kind,
            ErrorKind::TypeError
        );
    }
}
