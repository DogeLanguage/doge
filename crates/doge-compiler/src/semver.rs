//! SemVer 2.0.0 versions and Cargo-style version requirements, for `doge.toml`'s
//! `version` and `doge` keys. Hand-written: the grammar is small and fixed.

use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// Pre-release identifiers; empty for a release. Build metadata is dropped: it
    /// never affects precedence.
    pre: Vec<Identifier>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Identifier {
    Numeric(u64),
    Alphanumeric(String),
}

impl Ord for Identifier {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Identifier::Numeric(a), Identifier::Numeric(b)) => a.cmp(b),
            (Identifier::Numeric(_), Identifier::Alphanumeric(_)) => Ordering::Less,
            (Identifier::Alphanumeric(_), Identifier::Numeric(_)) => Ordering::Greater,
            (Identifier::Alphanumeric(a), Identifier::Alphanumeric(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for Identifier {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    /// SemVer precedence: a pre-release sorts before its release.
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Version {
    fn release(major: u64, minor: u64, patch: u64) -> Version {
        Version {
            major,
            minor,
            patch,
            pre: Vec::new(),
        }
    }
}

/// `MAJOR.MINOR.PATCH[-pre][+build]` exactly as SemVer 2.0.0 defines it; the error
/// says what is wrong.
pub fn parse_version(text: &str) -> Result<Version, String> {
    let (rest, build) = match text.split_once('+') {
        Some((rest, build)) => (rest, Some(build)),
        None => (text, None),
    };
    let (core, pre) = match rest.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (rest, None),
    };
    let numbers: Vec<&str> = core.split('.').collect();
    let [major, minor, patch] = numbers.as_slice() else {
        return Err("a version has three numbers, MAJOR.MINOR.PATCH".to_string());
    };
    let mut version = Version::release(number(major)?, number(minor)?, number(patch)?);
    if let Some(pre) = pre {
        version.pre = identifiers(pre, "pre-release")?
            .into_iter()
            .map(pre_identifier)
            .collect::<Result<_, _>>()?;
    }
    if let Some(build) = build {
        identifiers(build, "build")?;
    }
    Ok(version)
}

fn number(part: &str) -> Result<u64, String> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("{part:?} is not a number"));
    }
    if part.len() > 1 && part.starts_with('0') {
        return Err(format!("{part:?} has a leading zero"));
    }
    part.parse()
        .map_err(|_| format!("{part:?} is too large for a version number"))
}

fn identifiers<'a>(text: &'a str, what: &str) -> Result<Vec<&'a str>, String> {
    let parts: Vec<&str> = text.split('.').collect();
    for part in &parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(format!(
                "the {what} part {text:?} must be dot-separated letters, digits, and -"
            ));
        }
    }
    Ok(parts)
}

fn pre_identifier(part: &str) -> Result<Identifier, String> {
    if part.bytes().all(|b| b.is_ascii_digit()) {
        number(part).map(Identifier::Numeric)
    } else {
        Ok(Identifier::Alphanumeric(part.to_string()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Exact,
    Greater,
    GreaterEq,
    Less,
    LessEq,
    Tilde,
    Caret,
}

/// One comparator; a missing minor or patch is a wildcard, as in Cargo.
#[derive(Debug, Clone, PartialEq)]
struct Comparator {
    op: Op,
    major: u64,
    minor: Option<u64>,
    patch: Option<u64>,
    pre: Vec<Identifier>,
}

/// Comma-separated comparators that must all hold, with Cargo's meaning: `1.2`
/// is `^1.2`, `~1.2.3`, `>=0.3, <0.5`, `=1.0.0`, `1.*`, `*`.
#[derive(Debug, Clone, PartialEq)]
pub struct Requirement(Vec<Comparator>);

pub fn parse_requirement(text: &str) -> Result<Requirement, String> {
    let text = text.trim();
    if text == "*" {
        return Ok(Requirement(Vec::new()));
    }
    text.split(',')
        .map(|part| comparator(part.trim()))
        .collect::<Result<_, _>>()
        .map(Requirement)
}

fn comparator(text: &str) -> Result<Comparator, String> {
    let (op, rest) = [
        (">=", Op::GreaterEq),
        ("<=", Op::LessEq),
        (">", Op::Greater),
        ("<", Op::Less),
        ("=", Op::Exact),
        ("~", Op::Tilde),
        ("^", Op::Caret),
    ]
    .into_iter()
    .find_map(|(prefix, op)| {
        text.strip_prefix(prefix)
            .map(|rest| (op, rest.trim_start()))
    })
    .unwrap_or((Op::Caret, text));
    if rest.is_empty() {
        return Err("a requirement needs a version, like >=0.3".to_string());
    }
    let (core, pre) = match rest.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (rest, None),
    };
    let mut parts = core.split('.');
    let major = parts.next().unwrap_or_default();
    let minor = wildcard_part(parts.next())?;
    let patch = wildcard_part(parts.next())?;
    if parts.next().is_some() {
        return Err(format!("{rest:?} has more than three numbers"));
    }
    if minor.is_none() && patch.is_some() {
        return Err(format!("{rest:?} has a wildcard before a number"));
    }
    let wildcard = minor.is_none() || patch.is_none();
    let starred = core.split('.').any(|part| matches!(part, "*" | "x" | "X"));
    if starred && op != Op::Caret && op != Op::Exact {
        return Err(format!("{text:?} mixes an operator with a * wildcard"));
    }
    let pre = match pre {
        Some(_) if wildcard => return Err(format!("{rest:?} has a pre-release but no patch")),
        Some(pre) => identifiers(pre, "pre-release")?
            .into_iter()
            .map(pre_identifier)
            .collect::<Result<_, _>>()?,
        None => Vec::new(),
    };
    let op = if starred { Op::Exact } else { op };
    Ok(Comparator {
        op,
        major: number(major)?,
        minor,
        patch,
        pre,
    })
}

/// `None` for a missing part or a `*`/`x` wildcard.
fn wildcard_part(part: Option<&str>) -> Result<Option<u64>, String> {
    match part {
        None | Some("*" | "x" | "X") => Ok(None),
        Some(part) => number(part).map(Some),
    }
}

impl Requirement {
    /// A pre-release only matches a comparator naming the same `MAJOR.MINOR.PATCH`
    /// with a pre-release, so `>=1.0` never picks `2.0.0-alpha`.
    pub fn matches(&self, version: &Version) -> bool {
        self.0.iter().all(|c| c.matches(version))
            && (version.pre.is_empty()
                || self.0.iter().any(|c| {
                    !c.pre.is_empty()
                        && (c.major, c.minor, c.patch)
                            == (version.major, Some(version.minor), Some(version.patch))
                }))
    }
}

impl Requirement {
    /// Whether `version` falls short of a lower bound, as opposed to being past an
    /// upper one.
    pub fn is_above(&self, version: &Version) -> bool {
        self.0.iter().any(|c| match c.op {
            Op::Less | Op::LessEq => false,
            Op::Greater if c.patch.is_none() => *version < c.bump(),
            Op::Greater => *version <= c.lowest(),
            _ => *version < c.lowest(),
        })
    }
}

impl Comparator {
    fn lowest(&self) -> Version {
        Version {
            major: self.major,
            minor: self.minor.unwrap_or(0),
            patch: self.patch.unwrap_or(0),
            pre: self.pre.clone(),
        }
    }

    /// The first version past every one a wildcard (or `~`/`^`) covers.
    fn bump(&self) -> Version {
        match (self.minor, self.patch) {
            (None, _) => Version::release(self.major.saturating_add(1), 0, 0),
            (Some(minor), None) => Version::release(self.major, minor.saturating_add(1), 0),
            (Some(minor), Some(patch)) => {
                Version::release(self.major, minor, patch.saturating_add(1))
            }
        }
    }

    fn tilde_upper(&self) -> Version {
        match self.minor {
            None => Version::release(self.major.saturating_add(1), 0, 0),
            Some(minor) => Version::release(self.major, minor.saturating_add(1), 0),
        }
    }

    fn caret_upper(&self) -> Version {
        match (self.major, self.minor, self.patch) {
            (0, Some(0), Some(patch)) => Version::release(0, 0, patch.saturating_add(1)),
            (0, Some(minor), _) => Version::release(0, minor.saturating_add(1), 0),
            (major, _, _) => Version::release(major.saturating_add(1), 0, 0),
        }
    }

    fn matches(&self, v: &Version) -> bool {
        let low = self.lowest();
        let exact = self.patch.is_some();
        match self.op {
            Op::Exact if exact => *v == low,
            Op::Exact => *v >= low && *v < self.bump(),
            Op::Greater if exact => *v > low,
            Op::Greater => *v >= self.bump(),
            Op::GreaterEq => *v >= low,
            Op::Less => *v < low,
            Op::LessEq if exact => *v <= low,
            Op::LessEq => *v < self.bump(),
            Op::Tilde => *v >= low && *v < self.tilde_upper(),
            Op::Caret => *v >= low && *v < self.caret_upper(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        parse_version(text).expect("a valid version")
    }

    fn holds(req: &str, version: &str) -> bool {
        parse_requirement(req)
            .expect("a valid requirement")
            .matches(&v(version))
    }

    #[test]
    fn valid_versions_parse() {
        for text in [
            "0.0.0",
            "1.2.3",
            "10.20.30",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-0.3.7",
            "1.0.0-x.7.z.92",
            "1.0.0+20130313144700",
            "1.0.0-beta+exp.sha.5114f85",
            "1.0.0-x-y-z.--",
        ] {
            assert!(parse_version(text).is_ok(), "{text}");
        }
    }

    #[test]
    fn invalid_versions_say_why() {
        for (text, why) in [
            ("1.2", "three numbers"),
            ("1.2.3.4", "three numbers"),
            ("01.2.3", "leading zero"),
            ("1.2.3-01", "leading zero"),
            ("1.2.x", "not a number"),
            ("v1.2.3", "not a number"),
            ("1.2.3-", "pre-release"),
            ("1.2.3-a..b", "pre-release"),
            ("1.2.3+", "build"),
            ("1.2.3-é", "pre-release"),
            ("", "three numbers"),
        ] {
            let err = parse_version(text).expect_err(text);
            assert!(err.contains(why), "{text}: {err}");
        }
    }

    #[test]
    fn precedence_follows_the_spec() {
        let ordered = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "2.0.0",
            "2.1.0",
            "2.1.1",
        ];
        for pair in ordered.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
        assert_eq!(v("1.0.0+a"), v("1.0.0+b"));
    }

    #[test]
    fn requirements_match_like_cargo() {
        let cases = [
            ("0.3", "0.3.6", true),
            ("0.3", "0.4.0", false),
            ("^1.2.3", "1.9.0", true),
            ("^1.2.3", "2.0.0", false),
            ("^0.0.3", "0.0.4", false),
            ("~1.2.3", "1.2.9", true),
            ("~1.2.3", "1.3.0", false),
            ("~1", "1.9.9", true),
            (">=0.3", "0.3.0", true),
            (">=0.3", "0.2.9", false),
            (">=0.3, <0.5", "0.4.9", true),
            (">=0.3, <0.5", "0.5.0", false),
            (">0.3", "0.3.9", false),
            (">0.3", "0.4.0", true),
            (">0.3.1", "0.3.2", true),
            ("<=0.3", "0.3.9", true),
            ("<=0.3", "0.4.0", false),
            ("<=0.3.1", "0.3.1", true),
            ("=0.3.6", "0.3.6", true),
            ("=0.3.6", "0.3.7", false),
            ("=0.3", "0.3.7", true),
            ("1.*", "1.5.0", true),
            ("1.*", "2.0.0", false),
            ("1.2.x", "1.2.7", true),
            ("*", "9.9.9", true),
        ];
        for (req, version, expected) in cases {
            assert_eq!(holds(req, version), expected, "{req} vs {version}");
        }
    }

    #[test]
    fn a_requirement_knows_when_a_version_is_too_old() {
        let req = parse_requirement(">=0.4, <0.6").expect("valid");
        assert!(req.is_above(&v("0.3.9")));
        assert!(!req.is_above(&v("0.6.0")));
        assert!(parse_requirement(">0.3")
            .expect("valid")
            .is_above(&v("0.3.5")));
        assert!(!parse_requirement("<0.3")
            .expect("valid")
            .is_above(&v("0.1.0")));
    }

    #[test]
    fn a_prerelease_needs_an_explicit_opt_in() {
        assert!(!holds(">=1.0", "2.0.0-alpha"));
        assert!(holds(">=2.0.0-alpha", "2.0.0-beta"));
        assert!(!holds(">=2.0.0-alpha", "2.0.1-beta"));
    }

    #[test]
    fn malformed_requirements_are_errors() {
        for text in [
            "",
            ">=",
            "1.2.3.4",
            "abc",
            "1.*.3",
            ">=1.*",
            "1.2-alpha",
            "01.2",
        ] {
            assert!(parse_requirement(text).is_err(), "{text}");
        }
    }
}
