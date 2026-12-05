use super::*;
use crate::ast::{FormatSpec, DECIMAL_TYPES, FORMAT_TYPES};

const SPEC_SHAPE_HINT: &str =
    "a spec reads [[fill]align][sign][0][width][, or _][.precision][type], like {price:>10,.2f}";

/// What is wrong with a format spec, at a character offset into its text.
#[derive(Debug, PartialEq)]
enum Problem {
    Empty,
    Hole {
        at: usize,
    },
    UnknownType {
        at: usize,
        letter: char,
    },
    OutOfPlace {
        at: usize,
    },
    PrecisionWithoutDigits {
        at: usize,
    },
    TooWide {
        at: usize,
        end: usize,
        precision: bool,
    },
    PrecisionWithoutDecimals {
        at: usize,
        end: usize,
        kind: Option<char>,
    },
    GroupingWithBase {
        at: usize,
        letter: char,
    },
}

impl Lexer {
    /// The format spec between a hole's `:` at `colon` and its closing `}` at
    /// `close`, or `None` (with the error reported) when its shape is wrong.
    pub(super) fn lex_spec(
        &mut self,
        chars: &[char],
        ln: u32,
        colon: usize,
        close: usize,
    ) -> Option<FormatSpec> {
        let start = colon + 1;
        match read_spec(&chars[start..close]) {
            Ok(mut spec) => {
                spec.span = self.span(ln, start, close);
                Some(spec)
            }
            Err(problem) => {
                let at = |offset: usize| start + offset;
                let text =
                    |from: usize, to: usize| chars[at(from)..at(to)].iter().collect::<String>();
                let diag = match problem {
                    Problem::Empty => self
                        .diag(
                            codes::FORMAT_EMPTY,
                            self.span(ln, colon, start),
                            "this : starts a format spec but nothing follows it",
                        )
                        .with_hint("drop the :, or add a spec like {x:.2f}"),
                    Problem::Hole { at: from } => self
                        .diag(
                            codes::FORMAT_DYNAMIC,
                            self.span(ln, at(from), close),
                            "a format spec is fixed text, so it cannot hold a {…} hole",
                        )
                        .with_hint("pad with a method instead: str(x).pad_start(w)"),
                    Problem::UnknownType { at: from, letter } => self
                        .diag(
                            codes::FORMAT_CONFUSED,
                            self.span(ln, at(from), at(from) + 1),
                            format!("{letter} is not a format type doge knows"),
                        )
                        .with_hint("types are f e % x X o b, like {price:.2f}"),
                    Problem::OutOfPlace { at: from } => self
                        .diag(
                            codes::FORMAT_CONFUSED,
                            self.span(ln, at(from), close),
                            format!(
                                "{} is out of place in this format spec",
                                text(from, close - start)
                            ),
                        )
                        .with_hint(SPEC_SHAPE_HINT),
                    Problem::PrecisionWithoutDigits { at: from } => self
                        .diag(
                            codes::FORMAT_CONFUSED,
                            self.span(ln, at(from), at(from) + 1),
                            "this . starts a precision but no digits follow it",
                        )
                        .with_hint("write how many digits go after the point, like .2f"),
                    Problem::TooWide {
                        at: from,
                        end,
                        precision,
                    } => {
                        let (what, verb) = if precision {
                            ("precision", "writes")
                        } else {
                            ("width", "pads to")
                        };
                        self.diag(
                            codes::FORMAT_TOO_WIDE,
                            self.span(ln, at(from), at(end)),
                            format!(
                                "a {what} of {} is more than doge {verb} ({} at most)",
                                text(from, end),
                                u16::MAX
                            ),
                        )
                        .with_hint(format!("use a {what} of at most {}", u16::MAX))
                    }
                    Problem::PrecisionWithoutDecimals {
                        at: from,
                        end,
                        kind,
                    } => {
                        let precision = text(from, end);
                        let hint = match kind {
                            Some(kind) => {
                                format!("drop the {precision}: {kind} writes no decimals")
                            }
                            None => format!("end the spec with one, like {precision}f"),
                        };
                        self.diag(
                            codes::FORMAT_PRECISION,
                            self.span(ln, at(from), at(end)),
                            format!("{precision} needs a type that has decimals (f, e, or %)"),
                        )
                        .with_hint(hint)
                    }
                    Problem::GroupingWithBase { at: from, letter } => self
                        .diag(
                            codes::FORMAT_CONFUSED,
                            self.span(ln, at(from), at(from) + 1),
                            format!(", groups decimal digits, so it cannot go with {letter}"),
                        )
                        .with_hint(format!(
                            "group {letter} digits in fours with _, like {{n:_{letter}}}"
                        )),
                };
                self.report(diag, false);
                None
            }
        }
    }
}

/// Read a spec's text against the shape
/// `[[fill]align][sign][0][width][grouping][.precision][type]`.
fn read_spec(text: &[char]) -> Result<FormatSpec, Problem> {
    if text.is_empty() {
        return Err(Problem::Empty);
    }
    if let Some(at) = text.iter().position(|&c| c == '{' || c == '}') {
        return Err(Problem::Hole { at });
    }
    let is_align = |c: Option<&char>| c.is_some_and(|c| "<>^".contains(*c));
    let mut at = 0;
    let fill = is_align(text.get(1)).then(|| text[0]);
    at += usize::from(fill.is_some());
    let align = text.get(at).copied().filter(|c| is_align(Some(c)));
    at += usize::from(align.is_some());
    let sign = text.get(at).copied().filter(|c| "-+ ".contains(*c));
    at += usize::from(sign.is_some());
    let zero = text.get(at) == Some(&'0');
    at += usize::from(zero);
    let width = read_number(text, &mut at, false)?;
    let grouping = text.get(at).copied().filter(|c| ",_".contains(*c));
    let grouping_at = at;
    at += usize::from(grouping.is_some());
    let precision_at = at;
    let precision = if text.get(at) == Some(&'.') {
        at += 1;
        match read_number(text, &mut at, true)? {
            Some(digits) => Some(digits),
            None => return Err(Problem::PrecisionWithoutDigits { at: precision_at }),
        }
    } else {
        None
    };
    let precision_end = at;
    let kind = text.get(at).copied().filter(|c| FORMAT_TYPES.contains(c));
    at += usize::from(kind.is_some());
    if let Some(&letter) = text.get(at) {
        return Err(if kind.is_none() && at + 1 == text.len() {
            Problem::UnknownType { at, letter }
        } else {
            Problem::OutOfPlace { at }
        });
    }
    let has_decimals = kind.is_some_and(|kind| DECIMAL_TYPES.contains(&kind));
    if precision.is_some() && !has_decimals {
        return Err(Problem::PrecisionWithoutDecimals {
            at: precision_at,
            end: precision_end,
            kind,
        });
    }
    if let (Some(','), Some(letter), false) = (grouping, kind, has_decimals) {
        return Err(Problem::GroupingWithBase {
            at: grouping_at,
            letter,
        });
    }
    Ok(FormatSpec {
        fill,
        align,
        sign,
        zero,
        width,
        grouping,
        precision,
        kind,
        span: Span::default(),
    })
}

/// A run of digits at `at` as a width or precision, moving `at` past it.
fn read_number(text: &[char], at: &mut usize, precision: bool) -> Result<Option<u16>, Problem> {
    let start = *at;
    while text.get(*at).is_some_and(char::is_ascii_digit) {
        *at += 1;
    }
    if *at == start {
        return Ok(None);
    }
    let digits: String = text[start..*at].iter().collect();
    digits.parse().map(Some).map_err(|_| Problem::TooWide {
        at: start,
        end: *at,
        precision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<FormatSpec, Problem> {
        read_spec(&text.chars().collect::<Vec<_>>())
    }

    #[test]
    fn every_part_reads_in_order() {
        let spec = read("*^+010,.2f").expect("a full spec reads");
        assert_eq!(spec.to_string(), "*^+010,.2f");
        assert_eq!(
            (spec.fill, spec.align, spec.sign, spec.zero),
            (Some('*'), Some('^'), Some('+'), true)
        );
        assert_eq!(
            (spec.width, spec.grouping, spec.precision, spec.kind),
            (Some(10), Some(','), Some(2), Some('f'))
        );
    }

    #[test]
    fn an_align_character_can_be_the_fill() {
        let spec = read("<<5").expect("fill < then align <");
        assert_eq!(
            (spec.fill, spec.align, spec.width),
            (Some('<'), Some('<'), Some(5))
        );
        let spec = read("03").expect("zero then width");
        assert!(spec.zero && spec.width == Some(3));
        let spec = read(" ").expect("a space is the sign");
        assert_eq!((spec.fill, spec.sign), (None, Some(' ')));
    }

    #[test]
    fn a_bad_shape_names_its_problem() {
        assert_eq!(read("").err(), Some(Problem::Empty));
        assert_eq!(read(">{w}").err(), Some(Problem::Hole { at: 1 }));
        assert_eq!(
            read("q").err(),
            Some(Problem::UnknownType { at: 0, letter: 'q' })
        );
        assert_eq!(read(".2f,").err(), Some(Problem::OutOfPlace { at: 3 }));
        assert_eq!(
            read(".f").err(),
            Some(Problem::PrecisionWithoutDigits { at: 0 })
        );
        assert_eq!(
            read(".2").err(),
            Some(Problem::PrecisionWithoutDecimals {
                at: 0,
                end: 2,
                kind: None
            })
        );
        assert_eq!(
            read("99999").err(),
            Some(Problem::TooWide {
                at: 0,
                end: 5,
                precision: false
            })
        );
        assert_eq!(
            read(",x").err(),
            Some(Problem::GroupingWithBase { at: 0, letter: 'x' })
        );
        assert!(read("_x").is_ok());
    }
}
