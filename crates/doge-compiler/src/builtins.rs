//! The compiler-side view of the always-in-scope builtins. Every entry must have a
//! matching function in the runtime `builtins`, as [`crate::stdlib`] mirrors the
//! runtime `stdlib`.

use crate::ast::BindError;

/// How a direct builtin call is emitted. A builtin used as a value goes through
/// the runtime's `natives` registry instead, whatever its shape.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BuiltinShape {
    /// Returns `Result` at runtime, so the emitted call threads `?`/labeled-break.
    /// Arguments pass by reference; an omitted optional one passes as `none`.
    Fallible,
    /// Cannot fail: the emitted call is used directly.
    Infallible,
    /// `range`: one argument (`0..n`), two (`a..b`), or three (with a step), as
    /// a fallible call with the runtime's three-argument shape.
    Range,
    /// No argument or one, a fallible call taking `Option<&Value>`, so an omitted
    /// argument differs from a passed `none`: `gib` (a prompt), `set`, and `list`.
    Optional,
    /// [`BuiltinShape::Fallible`], also handed the engine running it, which
    /// calls a `key` function or reads the class tree.
    Engine,
    /// [`BuiltinShape::Fallible`], also handed an engine that only an object's
    /// `show` hook needs: `str`.
    Shows,
    /// Any number of arguments, passed as one slice.
    Variadic,
}

/// One builtin; `hint` is the call shape shown in arity diagnostics. `params`
/// names every parameter (a variadic builtin's one name stands for all of
/// them). The first `min_arity` are given by position only; the optional ones
/// after them may also be given by name.
pub struct BuiltinFn {
    pub name: &'static str,
    pub runtime_fn: &'static str,
    pub min_arity: usize,
    pub max_arity: usize,
    pub params: &'static [&'static str],
    pub shape: BuiltinShape,
    pub hint: &'static str,
}

/// The `max_arity` of a builtin that takes any number of arguments.
pub const ANY_COUNT: usize = usize::MAX;

impl BuiltinFn {
    pub fn arity_range(&self) -> (usize, usize) {
        (self.min_arity, self.max_arity)
    }

    pub fn accepts(&self, argc: usize) -> bool {
        (self.min_arity..=self.max_arity).contains(&argc)
    }

    /// What it accepts: its optional parameters by position or name, except
    /// `range`'s, whose first argument means its end when it is alone.
    pub fn signature(&self) -> NativeSignature {
        let native = NativeSignature {
            hint: Some(self.hint),
            ..NativeSignature::native(self.params, self.min_arity)
        };
        match self.shape {
            BuiltinShape::Variadic => NativeSignature {
                names: &[],
                positional_only: 0,
                rest: self.params.first().copied(),
                ..native
            },
            BuiltinShape::Range => NativeSignature {
                positional_only: self.max_arity,
                ..native
            },
            _ => native,
        }
    }

    /// The parameters a keyword argument may name.
    pub fn keywords(&self) -> &'static [&'static str] {
        self.signature().keywords()
    }

    /// [`NativeSignature::bind`] for this builtin.
    pub fn bind(
        &self,
        positional: usize,
        kwargs: &[&str],
    ) -> Result<Vec<Option<usize>>, BindError> {
        self.signature().bind(positional, kwargs)
    }
}

/// What a builtin, a stdlib function, or a collection method accepts, as the
/// runtime's `Signature` reads it when such a callee runs through a value:
/// `names` in order, the first `required` needed and the first
/// `positional_only` given by position only, and `rest` gathering any further
/// positional arguments.
#[derive(Clone, Copy)]
pub struct NativeSignature {
    pub names: &'static [&'static str],
    pub required: usize,
    pub positional_only: usize,
    pub rest: Option<&'static str>,
    /// The call shape its hints show, from its table entry.
    pub hint: Option<&'static str>,
}

impl NativeSignature {
    /// Required parameters by position only, optional ones by position or name.
    pub const fn native(names: &'static [&'static str], required: usize) -> Self {
        NativeSignature {
            names,
            required,
            positional_only: required,
            rest: None,
            hint: None,
        }
    }

    pub fn max(&self) -> Option<usize> {
        self.rest.is_none().then_some(self.names.len())
    }

    /// The parameters a keyword argument may name.
    pub fn keywords(&self) -> &'static [&'static str] {
        self.names.get(self.positional_only..).unwrap_or(&[])
    }

    /// Binds `positional` arguments and then keyword arguments named `kwargs`:
    /// for each named parameter in order, the index of its argument in written
    /// order (positionals first, then keywords), or `None` when it is omitted,
    /// then the positional arguments `rest` gathers. Errors come in the order
    /// a reader meets them, as for a user function.
    pub fn bind(
        &self,
        positional: usize,
        kwargs: &[&str],
    ) -> Result<Vec<Option<usize>>, BindError> {
        let got = positional + kwargs.len();
        let named = self.names.len();
        if self.rest.is_none() && positional > named {
            return Err(BindError::TooMany { got });
        }
        let mut slots: Vec<Option<usize>> =
            (0..named).map(|i| (i < positional).then_some(i)).collect();
        for (index, &kwarg) in kwargs.iter().enumerate() {
            let name = kwarg.to_string();
            let Some(at) = self.names.iter().position(|param| *param == kwarg) else {
                if self.rest == Some(kwarg) {
                    return Err(BindError::VarargKw { index, name });
                }
                return Err(BindError::UnknownKw { index, name });
            };
            if at < self.positional_only {
                return Err(BindError::PositionalOnly { index, name });
            }
            if slots[at].is_some() {
                return Err(BindError::Repeated { index, name });
            }
            slots[at] = Some(positional + index);
        }
        let filled = self.names.iter().zip(&slots).take(self.required);
        let filled = filled.map(|(name, slot)| (*name, slot.is_some()));
        if let Some(err) = BindError::unfilled(filled, self.required, got) {
            return Err(err);
        }
        slots.extend((named..positional).map(Some));
        Ok(slots)
    }
}

/// `params` with the first `min_arity` required, then `shape` and `hint`.
macro_rules! builtin {
    ($name:literal => $runtime_fn:literal ($min:expr, $max:expr) [$($param:literal),*] $shape:ident, $hint:literal) => {
        BuiltinFn {
            name: $name,
            runtime_fn: $runtime_fn,
            min_arity: $min,
            max_arity: $max,
            params: &[$($param),*],
            shape: BuiltinShape::$shape,
            hint: $hint,
        }
    };
}

pub const BUILTINS: &[BuiltinFn] = &[
    builtin!("len" => "len" (1, 1) ["thing"] Fallible, "len(thing)"),
    builtin!("str" => "to_str" (1, 1) ["thing"] Shows, "str(thing)"),
    builtin!("int" => "to_int" (1, 2) ["thing", "base"] Fallible, "int(thing) or int(text, base)"),
    builtin!("float" => "to_float" (1, 1) ["thing"] Fallible, "float(thing)"),
    builtin!("bytes" => "to_bytes" (1, 1) ["thing"] Fallible, "bytes(thing)"),
    builtin!("char" => "to_char" (1, 1) ["code_point"] Fallible, "char(code_point)"),
    builtin!("dec" => "to_decimal" (1, 1) ["thing"] Fallible, "dec(thing)"),
    builtin!("range" => "range" (1, 3) ["start", "stop", "step"] Range,
        "range(n), range(a, b), or range(a, b, step)"),
    builtin!("gib" => "gib" (0, 1) ["prompt"] Optional, "gib() or gib(\"prompt\")"),
    builtin!("set" => "to_set" (0, 1) ["items"] Optional, "set() or set(items)"),
    builtin!("list" => "to_list" (0, 1) ["items"] Optional, "list() or list(items)"),
    builtin!("type" => "type_of" (1, 1) ["thing"] Infallible, "type(thing)"),
    builtin!("isa" => "isa" (2, 2) ["thing", "class"] Engine, "isa(thing, Class)"),
    builtin!("sorted" => "sorted" (1, 3) ["items", "key", "reverse"] Engine,
        "sorted(items) or sorted(items, key = f, reverse = true)"),
    builtin!("sum" => "sum" (1, 1) ["items"] Fallible, "sum(items)"),
    builtin!("min" => "min" (1, 2) ["items", "key"] Engine, "min(items) or min(items, key = f)"),
    builtin!("max" => "max" (1, 2) ["items", "key"] Engine, "max(items) or max(items, key = f)"),
    builtin!("enumerate" => "enumerate" (1, 2) ["items", "start"] Fallible,
        "enumerate(items) or enumerate(items, start = 1)"),
    builtin!("zip" => "zip" (0, ANY_COUNT) ["items"] Variadic, "zip(xs, ys)"),
];

pub fn builtin(name: &str) -> Option<&'static BuiltinFn> {
    BUILTINS.iter().find(|b| b.name == name)
}

/// Builtins are always in scope and never redefinable.
pub fn is_builtin(name: &str) -> bool {
    builtin(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_names_resolve_and_unknown_do_not() {
        assert!(is_builtin("len"));
        assert!(is_builtin("range"));
        assert!(!is_builtin("nope"));
        assert!(builtin("str").is_some());
    }

    #[test]
    fn accepts_reflects_declared_arities() {
        let range = builtin("range").unwrap();
        assert!(range.accepts(1));
        assert!(range.accepts(3));
        assert!(!range.accepts(4));
        assert!(!range.accepts(0));

        let len = builtin("len").unwrap();
        assert!(len.accepts(1));
        assert!(!len.accepts(2));
        assert_eq!(builtin("gib").unwrap().arity_range(), (0, 1));
    }

    #[test]
    fn optional_parameters_bind_by_name_and_required_ones_by_position() {
        let sorted = builtin("sorted").unwrap();
        assert_eq!(sorted.bind(1, &[]), Ok(vec![Some(0), None, None]));
        assert_eq!(
            sorted.bind(1, &["reverse"]),
            Ok(vec![Some(0), None, Some(1)])
        );
        assert_eq!(
            sorted.bind(1, &["reverse", "key"]),
            Ok(vec![Some(0), Some(2), Some(1)])
        );
        assert!(matches!(
            sorted.bind(0, &["items"]),
            Err(BindError::PositionalOnly { index: 0, .. })
        ));
        assert!(matches!(
            sorted.bind(2, &["key"]),
            Err(BindError::Repeated { index: 0, .. })
        ));
        assert!(matches!(
            sorted.bind(1, &["nope"]),
            Err(BindError::UnknownKw { index: 0, .. })
        ));
        assert!(matches!(
            sorted.bind(0, &["key"]),
            Err(BindError::Missing { .. })
        ));
        assert_eq!(sorted.bind(4, &[]), Err(BindError::TooMany { got: 4 }));
        let zip = builtin("zip").unwrap();
        assert_eq!(zip.bind(3, &[]), Ok(vec![Some(0), Some(1), Some(2)]));
        assert!(matches!(
            zip.bind(0, &["items"]),
            Err(BindError::VarargKw { index: 0, .. })
        ));
        assert!(zip.keywords().is_empty());
        assert!(builtin("len").unwrap().keywords().is_empty());
        let range = builtin("range").unwrap();
        assert!(range.keywords().is_empty());
        assert!(matches!(
            range.bind(1, &["step"]),
            Err(BindError::PositionalOnly { index: 0, .. })
        ));
    }
}
