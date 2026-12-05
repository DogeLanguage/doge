use std::ops::Range;

use super::Expr;
use crate::diagnostics::arity_phrase;
use crate::token::Span;

/// One formal parameter in a function header: its name and, optionally, a
/// default value. A default is a literal (docs/SYNTAX.md §6), so it references no
/// names and is safe to evaluate fresh at every call site.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub default: Option<Expr>,
    pub span: Span,
}

/// Positional parameters in order, plus an optional trailing variadic (`many rest`)
/// that collects the surplus arguments into a List. The parser enforces the order:
/// required, then defaulted, then the variadic.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Params {
    pub params: Vec<Param>,
    pub vararg: Option<String>,
}

/// Where one parameter of a call gets its value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slot<'p> {
    Arg(usize),
    /// The keyword argument at this index, counted in call order.
    Kw(usize),
    /// The parameter's own default, evaluated fresh for this call.
    Default(&'p Expr),
}

/// How a call's arguments bind to a header: one slot per named parameter, then
/// the positional arguments the variadic gathers (`None` when there is no
/// variadic).
#[derive(Debug, Clone, PartialEq)]
pub struct BindPlan<'p> {
    pub slots: Vec<Slot<'p>>,
    pub rest: Option<Range<usize>>,
}

/// Why a call's arguments do not bind. `got` counts every argument, positional
/// and keyword; `index` is the offending keyword argument's position among the
/// keywords.
#[derive(Debug, Clone, PartialEq)]
pub enum BindError {
    TooMany {
        got: usize,
    },
    TooFew {
        got: usize,
    },
    UnknownKw {
        index: usize,
        name: String,
    },
    VarargKw {
        index: usize,
        name: String,
    },
    Repeated {
        index: usize,
        name: String,
    },
    /// Required parameters a keyword call left unfilled although it passed
    /// enough arguments: the keywords named optional ones instead.
    Missing {
        names: Vec<String>,
    },
    /// A builtin's required parameter, which only a position can fill.
    PositionalOnly {
        index: usize,
        name: String,
    },
}

impl BindError {
    /// The detail line both engines report for this error at a call to `label`.
    pub fn message(&self, label: &str, params: &Params) -> String {
        self.describe(label, || {
            arity_phrase(params.required(), params.max_positional())
        })
    }

    /// [`BindError::message`] for a callee whose accepted count `takes` words,
    /// e.g. `1 or 2 arguments`.
    pub fn describe(&self, label: &str, takes: impl FnOnce() -> String) -> String {
        match self {
            BindError::TooMany { got } | BindError::TooFew { got } => {
                format!("{label} takes {}, got {got}", takes())
            }
            BindError::PositionalOnly { name, .. } => {
                format!("{label} takes {name} by position, not by keyword")
            }
            BindError::UnknownKw { name, .. } => format!("{label} has no parameter {name}"),
            BindError::VarargKw { name, .. } => {
                format!("{name} is the many parameter and cannot be given by keyword")
            }
            BindError::Repeated { name, .. } => format!("{label} got parameter {name} twice"),
            BindError::Missing { names } => {
                let noun = if names.len() == 1 {
                    "parameter"
                } else {
                    "parameters"
                };
                format!("{label} is missing {noun} {}", names.join(", "))
            }
        }
    }

    /// The error for the required parameters (`names` paired with whether a
    /// call filled each) left unfilled once `got` arguments are bound, if any:
    /// too few arguments when `got` could not fill them all, else the ones the
    /// call skipped.
    pub fn unfilled<'n>(
        required: impl Iterator<Item = (&'n str, bool)>,
        count: usize,
        got: usize,
    ) -> Option<BindError> {
        let names: Vec<String> = required
            .filter(|(_, filled)| !filled)
            .map(|(name, _)| name.to_string())
            .collect();
        if names.is_empty() {
            None
        } else if got < count {
            Some(BindError::TooFew { got })
        } else {
            Some(BindError::Missing { names })
        }
    }
}

impl Params {
    pub fn is_empty(&self) -> bool {
        self.params.is_empty() && self.vararg.is_none()
    }

    pub fn has_vararg(&self) -> bool {
        self.vararg.is_some()
    }

    /// Parameters with no default: the minimum a call must supply.
    pub fn required(&self) -> usize {
        self.params.iter().filter(|p| p.default.is_none()).count()
    }

    /// The largest number of positional arguments the header can bind without a
    /// variadic parameter: every named parameter. `None` when a variadic is
    /// present (unbounded).
    pub fn max_positional(&self) -> Option<usize> {
        if self.has_vararg() {
            None
        } else {
            Some(self.params.len())
        }
    }

    /// The names the body binds: every parameter, then the variadic (which
    /// arrives as an already-packed List). This is what the compiled wrapper
    /// takes as value parameters.
    pub fn binding_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.params.iter().map(|p| p.name.clone()).collect();
        if let Some(rest) = &self.vararg {
            names.push(rest.clone());
        }
        names
    }

    /// Bind `positional` arguments followed by keyword arguments named `kwargs`:
    /// positionals fill parameters in order with any surplus going to the
    /// variadic, each keyword fills its named parameter, and a default fills
    /// whatever is left. Errors come in the order a reader meets them: surplus
    /// positionals, then each keyword left to right, then a missing parameter.
    pub fn bind_plan(&self, positional: usize, kwargs: &[&str]) -> Result<BindPlan<'_>, BindError> {
        let named = self.params.len();
        let got = positional + kwargs.len();
        if !self.has_vararg() && positional > named {
            return Err(BindError::TooMany { got });
        }
        let mut slots: Vec<Option<Slot>> = (0..named)
            .map(|i| (i < positional).then_some(Slot::Arg(i)))
            .collect();
        for (index, &kwarg) in kwargs.iter().enumerate() {
            let Some(param) = self.params.iter().position(|p| p.name == kwarg) else {
                let name = kwarg.to_string();
                if self.vararg.as_deref() == Some(kwarg) {
                    return Err(BindError::VarargKw { index, name });
                }
                return Err(BindError::UnknownKw { index, name });
            };
            if slots[param].is_some() {
                let name = kwarg.to_string();
                return Err(BindError::Repeated { index, name });
            }
            slots[param] = Some(Slot::Kw(index));
        }
        let required = self
            .params
            .iter()
            .zip(&slots)
            .filter(|(param, _)| param.default.is_none());
        let filled = required.map(|(param, slot)| (param.name.as_str(), slot.is_some()));
        if let Some(err) = BindError::unfilled(filled, self.required(), got) {
            return Err(err);
        }
        let slots = slots
            .into_iter()
            .zip(&self.params)
            .map(|(slot, param)| slot.or_else(|| param.default.as_ref().map(Slot::Default)))
            .collect::<Option<Vec<_>>>()
            .ok_or(BindError::TooFew { got })?;
        let rest = self.has_vararg().then(|| named.min(positional)..positional);
        Ok(BindPlan { slots, rest })
    }

    /// The call shape shown in an arity hint, e.g. `greet(name, mood = …, many rest)`.
    pub fn render(&self, callee: &str) -> String {
        format!("{callee}({})", self.parts().join(", "))
    }

    /// The header of a function `name` taking these parameters, e.g.
    /// `such greet much name, mood = …:` or `such greet:`.
    pub fn header(&self, name: &str) -> String {
        let parts = self.parts();
        if parts.is_empty() {
            format!("such {name}:")
        } else {
            format!("such {name} much {}:", parts.join(", "))
        }
    }

    fn parts(&self) -> Vec<String> {
        let mut parts: Vec<String> = self
            .params
            .iter()
            .map(|p| {
                if p.default.is_some() {
                    format!("{} = …", p.name)
                } else {
                    p.name.clone()
                }
            })
            .collect();
        if let Some(rest) = &self.vararg {
            parts.push(format!("many {rest}"));
        }
        parts
    }
}
