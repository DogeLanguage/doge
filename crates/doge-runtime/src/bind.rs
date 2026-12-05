//! Binding the arguments of a call that runs through a value: a method, a
//! closure, a lambda, a bound method, or a builtin passed around. The compiler
//! binds a call it can see by the same rules and words (guard
//! `run_time_binding_agrees_with_compile_time_binding`).

use std::borrow::Cow;

use crate::error::{DogeError, DogeResult};
use crate::functions::arity_phrase;
use crate::value::Value;

/// One keyword argument: the parameter it names, and its value.
pub type Keyword = (Cow<'static, str>, Value);

/// A call's arguments: the positional ones in order (a `many` spread already
/// in its place), then the keyword ones in written order.
#[derive(Default)]
pub struct CallArgs {
    pub positional: Vec<Value>,
    pub keywords: Vec<Keyword>,
}

impl From<Vec<Value>> for CallArgs {
    fn from(positional: Vec<Value>) -> Self {
        CallArgs {
            positional,
            keywords: Vec::new(),
        }
    }
}

impl CallArgs {
    /// A compiled call site's arguments, its keyword names known when it was
    /// compiled.
    pub fn keyed(positional: Vec<Value>, keywords: Vec<(&'static str, Value)>) -> Self {
        CallArgs {
            positional,
            keywords: keywords
                .into_iter()
                .map(|(name, value)| (Cow::Borrowed(name), value))
                .collect(),
        }
    }
}

/// What a callee accepts. `names` are its named parameters in order, the first
/// `required` without a default. A keyword argument may name any of them but
/// the first `positional_only`, which a builtin's required parameters are.
/// `rest` names the parameter gathering surplus positional arguments.
pub struct Signature<'a> {
    pub names: &'a [&'a str],
    pub required: usize,
    pub positional_only: usize,
    pub rest: Option<&'a str>,
    /// The call shape a keyword error's hint shows when the callee's table
    /// writes one out (a builtin's or stdlib function's), as the compiler's
    /// hint does; otherwise it is rendered from the parameters.
    pub shape: Option<&'a str>,
}

/// A bound call: per named parameter its argument, `None` when omitted, then
/// the positional arguments `rest` gathers.
pub struct Bound {
    pub slots: Vec<Option<Value>>,
    pub rest: Vec<Value>,
}

impl Signature<'_> {
    /// A user function's or method's: every parameter may be named.
    pub const fn named<'a>(
        names: &'a [&'a str],
        required: usize,
        rest: Option<&'a str>,
    ) -> Signature<'a> {
        Signature {
            names,
            required,
            positional_only: 0,
            rest,
            shape: None,
        }
    }

    /// A builtin's, a stdlib function's, or a collection method's: its
    /// `required` parameters by position only, the optional ones after them by
    /// position or name.
    pub const fn native<'a>(names: &'a [&'a str], required: usize) -> Signature<'a> {
        Signature {
            names,
            required,
            positional_only: required,
            rest: None,
            shape: None,
        }
    }

    /// The most positional arguments it takes, `None` for no limit.
    pub fn max(&self) -> Option<usize> {
        self.rest.is_none().then_some(self.names.len())
    }

    /// The arity error for a call to `label` with `got` arguments, its call
    /// shape as the hint.
    pub fn arity_error(&self, label: &str, got: usize) -> DogeError {
        DogeError::type_error(arity_phrase(label, self.required, self.max(), got))
            .with_hint(self.render(label))
    }

    /// Binds positional arguments to the parameters in order, any surplus to
    /// `rest`, then each keyword argument to the parameter it names. Errors come
    /// in the order a reader meets them: surplus positionals, then each keyword
    /// left to right, then a required parameter left unfilled.
    pub fn bind(&self, label: &str, args: CallArgs) -> DogeResult<Bound> {
        let CallArgs {
            mut positional,
            keywords,
        } = args;
        let named = self.names.len();
        let got = positional.len().saturating_add(keywords.len());
        if self.rest.is_none() && positional.len() > named {
            return Err(self.arity_error(label, got));
        }
        let rest = positional.split_off(positional.len().min(named));
        let mut slots: Vec<Option<Value>> = positional.into_iter().map(Some).collect();
        slots.resize(named, None);
        for (name, value) in keywords {
            let at = self.names.iter().position(|param| *param == name);
            let slot = at.and_then(|at| slots.get_mut(at));
            let wrong = match (at, slot) {
                (Some(at), _) if at < self.positional_only => {
                    format!("{label} takes {name} by position, not by keyword")
                }
                (Some(_), Some(slot)) if slot.is_none() => {
                    *slot = Some(value);
                    continue;
                }
                (Some(_), _) => format!("{label} got parameter {name} twice"),
                (None, _) if self.rest == Some(&*name) => {
                    format!("{name} is the many parameter and cannot be given by keyword")
                }
                (None, _) => format!("{label} has no parameter {name}"),
            };
            return Err(DogeError::type_error(wrong).with_hint(self.render(label)));
        }
        let missing: Vec<&str> = self
            .names
            .iter()
            .zip(&slots)
            .take(self.required)
            .filter(|(_, slot)| slot.is_none())
            .map(|(name, _)| *name)
            .collect();
        if !missing.is_empty() {
            if got < self.required {
                return Err(self.arity_error(label, got));
            }
            let noun = if missing.len() == 1 {
                "parameter"
            } else {
                "parameters"
            };
            let message = format!("{label} is missing {noun} {}", missing.join(", "));
            return Err(DogeError::type_error(message).with_hint(self.render(label)));
        }
        Ok(Bound { slots, rest })
    }

    /// [`Signature::bind`] for a user function or method: each omitted
    /// optional parameter gets `default(index)`, called in parameter order only
    /// once binding succeeds, and `rest` arrives as one List after them.
    pub fn bind_filled(
        &self,
        label: &str,
        args: CallArgs,
        mut default: impl FnMut(usize) -> DogeResult<Value>,
    ) -> DogeResult<Vec<Value>> {
        let named = self.names.len();
        let (mut values, gathered) = if args.keywords.is_empty() {
            let mut values = args.positional;
            let got = values.len();
            if got < self.required || self.max().is_some_and(|max| got > max) {
                return Err(self.arity_error(label, got));
            }
            let gathered = values.split_off(got.min(named));
            for at in values.len()..named {
                values.push(default(at)?);
            }
            (values, gathered)
        } else {
            let Bound { slots, rest } = self.bind(label, args)?;
            let mut values = Vec::with_capacity(named.saturating_add(1));
            for (at, slot) in slots.into_iter().enumerate() {
                values.push(match slot {
                    Some(value) => value,
                    None => default(at)?,
                });
            }
            (values, rest)
        };
        if self.rest.is_some() {
            values.push(Value::list(gathered));
        }
        Ok(values)
    }

    /// The call shape a keyword error's hint shows, e.g.
    /// `greet(name, mood = …, many rest)`; an optional parameter only a
    /// position fills shows as `[step]`.
    fn render(&self, label: &str) -> String {
        if let Some(shape) = self.shape {
            return shape.to_string();
        }
        let mut parts: Vec<String> = self
            .names
            .iter()
            .enumerate()
            .map(|(at, name)| {
                if at < self.required {
                    name.to_string()
                } else if at < self.positional_only {
                    format!("[{name}]")
                } else {
                    format!("{name} = …")
                }
            })
            .collect();
        parts.extend(self.rest.map(|rest| format!("many {rest}")));
        // A much function's label, `much (line 4)`, is no name to call it by:
        // `much` is a keyword, so no named function's label starts that way.
        if label.starts_with("much (") {
            return match parts.is_empty() {
                true => "call it with no arguments".to_string(),
                false => format!("call it with ({})", parts.join(", ")),
            };
        }
        format!("{label}({})", parts.join(", "))
    }
}

impl Bound {
    /// The arguments a native takes as a slice: each parameter's, an omitted one
    /// before a given one as `none` and omitted trailing ones left off, then
    /// what `rest` gathered.
    pub fn into_positional(self) -> Vec<Value> {
        let given = self
            .slots
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |last| last.saturating_add(1));
        let mut out: Vec<Value> = self
            .slots
            .into_iter()
            .take(given)
            .map(|slot| slot.unwrap_or(Value::None))
            .collect();
        out.extend(self.rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    const GREET: Signature = Signature::named(&["name", "mood"], 1, None);
    const PARTY: Signature = Signature::named(&["host"], 1, Some("guests"));
    const SORT: Signature = Signature::native(&["key", "reverse"], 0);
    const INDEX_OF: Signature = Signature::native(&["item", "start"], 1);

    fn ints(values: &[i64]) -> Vec<Value> {
        values.iter().map(|&n| Value::int(n)).collect()
    }

    fn texts(values: &[Value]) -> Vec<String> {
        values.iter().map(Value::to_string).collect()
    }

    fn slots(bound: &Bound) -> Vec<String> {
        bound
            .slots
            .iter()
            .map(|slot| slot.as_ref().map_or("-".to_string(), Value::to_string))
            .collect()
    }

    fn error(sig: &Signature, label: &str, args: CallArgs) -> (String, Option<String>) {
        let err = sig.bind(label, args).err().expect("a binding error");
        assert_eq!(err.kind, ErrorKind::TypeError);
        (err.message.clone(), err.hint().map(str::to_string))
    }

    #[test]
    fn positionals_fill_in_order_and_keywords_by_name() {
        let bound = GREET.bind("greet", ints(&[1]).into()).unwrap();
        assert_eq!(slots(&bound), ["1", "-"]);
        let args = CallArgs::keyed(
            Vec::new(),
            vec![("mood", Value::int(2)), ("name", Value::int(1))],
        );
        assert_eq!(slots(&GREET.bind("greet", args).unwrap()), ["1", "2"]);
        let bound = PARTY.bind("party", ints(&[1, 2, 3]).into()).unwrap();
        assert_eq!(
            (slots(&bound), texts(&bound.rest)),
            (vec!["1".into()], vec!["2".into(), "3".into()])
        );
    }

    #[test]
    fn errors_read_like_the_compiler_and_hint_the_call_shape() {
        let (message, hint) = error(
            &GREET,
            "greet",
            CallArgs::keyed(ints(&[1]), vec![("zz", Value::None)]),
        );
        assert_eq!(message, "greet has no parameter zz");
        assert_eq!(hint.as_deref(), Some("greet(name, mood = …)"));
        let (message, _) = error(
            &GREET,
            "greet",
            CallArgs::keyed(ints(&[1]), vec![("name", Value::None)]),
        );
        assert_eq!(message, "greet got parameter name twice");
        let (message, hint) = error(
            &PARTY,
            "party",
            CallArgs::keyed(ints(&[1]), vec![("guests", Value::None)]),
        );
        assert_eq!(
            message,
            "guests is the many parameter and cannot be given by keyword"
        );
        assert_eq!(hint.as_deref(), Some("party(host, many guests)"));
        let (message, hint) = error(
            &INDEX_OF,
            "List.index_of",
            CallArgs::keyed(Vec::new(), vec![("item", Value::None)]),
        );
        assert_eq!(
            message,
            "List.index_of takes item by position, not by keyword"
        );
        assert_eq!(hint.as_deref(), Some("List.index_of(item, start = …)"));
        let (message, hint) = error(&GREET, "greet", ints(&[1, 2, 3]).into());
        assert_eq!(
            (message.as_str(), hint),
            (
                "greet takes 1 or 2 arguments, got 3",
                Some("greet(name, mood = …)".to_string())
            )
        );
        let (message, hint) = error(
            &GREET,
            "greet",
            CallArgs::keyed(Vec::new(), vec![("mood", Value::None)]),
        );
        assert_eq!(message, "greet is missing parameter name");
        assert_eq!(hint.as_deref(), Some("greet(name, mood = …)"));
        let (_, hint) = error(&GREET, "much (line 4)", CallArgs::default());
        assert_eq!(hint.as_deref(), Some("call it with (name, mood = …)"));
    }

    #[test]
    fn a_native_reads_an_omitted_parameter_before_a_given_one_as_none() {
        let args = CallArgs::keyed(Vec::new(), vec![("reverse", Value::Bool(true))]);
        let bound = SORT.bind("List.sort", args).unwrap();
        assert_eq!(texts(&bound.into_positional()), ["none", "true"]);
        let bound = SORT.bind("List.sort", Vec::new().into()).unwrap();
        assert!(bound.into_positional().is_empty());
    }
}
