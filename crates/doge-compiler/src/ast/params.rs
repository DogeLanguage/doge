use std::ops::Range;

use super::{Expr, Params};
use crate::diagnostics::arity_phrase;

/// Where one parameter of a call gets its value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slot<'p> {
    /// The positional argument at this index.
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
    TooMany { got: usize },
    TooFew { got: usize },
    UnknownKw { index: usize, name: String },
    VarargKw { index: usize, name: String },
    Repeated { index: usize, name: String },
}

impl BindError {
    /// The detail line both engines report for this error at a call to `label`.
    pub fn message(&self, label: &str, params: &Params) -> String {
        match self {
            BindError::TooMany { got } | BindError::TooFew { got } => {
                let takes = arity_phrase(params.required(), params.max_positional());
                format!("{label} takes {takes}, got {got}")
            }
            BindError::UnknownKw { name, .. } => format!("{label} has no parameter {name}"),
            BindError::VarargKw { name, .. } => {
                format!("{name} is the many parameter and cannot be given by keyword")
            }
            BindError::Repeated { name, .. } => format!("{label} got parameter {name} twice"),
        }
    }
}

impl Params {
    /// True when the header declares no parameters at all.
    pub fn is_empty(&self) -> bool {
        self.params.is_empty() && self.vararg.is_none()
    }

    /// Whether a trailing `many rest` variadic parameter is present.
    pub fn has_vararg(&self) -> bool {
        self.vararg.is_some()
    }

    /// The number of leading parameters with no default — the minimum a call must
    /// supply.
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
        format!("{callee}({})", parts.join(", "))
    }
}
