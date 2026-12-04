//! The compiler-side view of the always-in-scope builtins. Every entry must have a
//! matching function in the runtime `builtins`, as [`crate::stdlib`] mirrors the
//! runtime `stdlib`.

/// How a direct builtin call is emitted. A builtin used as a value goes through
/// the runtime's `natives` registry instead, whatever its shape.
#[derive(Clone, Copy)]
pub enum BuiltinShape {
    /// Returns `Result` at runtime, so the emitted call threads `?`/labeled-break.
    /// Arguments pass by reference; an omitted optional one passes as `none`.
    Fallible,
    /// Cannot fail: the emitted call is used directly.
    Infallible,
    /// `range`: one argument (`0..n`) or two (`a..b`), each a fallible `range`
    /// call with the runtime's two-argument shape.
    Range,
    /// No argument or one, a fallible call taking `Option<&Value>`, so an omitted
    /// argument differs from a passed `none`: `gib` (a prompt) and `set`.
    Optional,
}

/// One builtin; `hint` is the call shape shown in arity diagnostics.
pub struct BuiltinFn {
    pub name: &'static str,
    pub runtime_fn: &'static str,
    pub min_arity: usize,
    pub max_arity: usize,
    pub shape: BuiltinShape,
    pub hint: &'static str,
}

impl BuiltinFn {
    pub fn arity_range(&self) -> (usize, usize) {
        (self.min_arity, self.max_arity)
    }

    pub fn accepts(&self, argc: usize) -> bool {
        (self.min_arity..=self.max_arity).contains(&argc)
    }

    /// The accepted-argument phrase for an arity diagnostic, e.g. `1 argument` or
    /// `1 or 2 arguments`, worded by the shared [`crate::diagnostics::arity_phrase`].
    pub fn arity_phrase(&self) -> String {
        crate::diagnostics::arity_phrase(self.min_arity, Some(self.max_arity))
    }
}

pub const BUILTINS: &[BuiltinFn] = &[
    BuiltinFn {
        name: "len",
        runtime_fn: "len",
        min_arity: 1,
        max_arity: 1,
        shape: BuiltinShape::Fallible,
        hint: "len(thing)",
    },
    BuiltinFn {
        name: "str",
        runtime_fn: "to_str",
        min_arity: 1,
        max_arity: 1,
        shape: BuiltinShape::Infallible,
        hint: "str(thing)",
    },
    BuiltinFn {
        name: "int",
        runtime_fn: "to_int",
        min_arity: 1,
        max_arity: 2,
        shape: BuiltinShape::Fallible,
        hint: "int(thing) or int(text, base)",
    },
    BuiltinFn {
        name: "float",
        runtime_fn: "to_float",
        min_arity: 1,
        max_arity: 1,
        shape: BuiltinShape::Fallible,
        hint: "float(thing)",
    },
    BuiltinFn {
        name: "bytes",
        runtime_fn: "to_bytes",
        min_arity: 1,
        max_arity: 1,
        shape: BuiltinShape::Fallible,
        hint: "bytes(thing)",
    },
    BuiltinFn {
        name: "char",
        runtime_fn: "to_char",
        min_arity: 1,
        max_arity: 1,
        shape: BuiltinShape::Fallible,
        hint: "char(code_point)",
    },
    BuiltinFn {
        name: "dec",
        runtime_fn: "to_decimal",
        min_arity: 1,
        max_arity: 1,
        shape: BuiltinShape::Fallible,
        hint: "dec(thing)",
    },
    BuiltinFn {
        name: "range",
        runtime_fn: "range",
        min_arity: 1,
        max_arity: 2,
        shape: BuiltinShape::Range,
        hint: "range(n) or range(a, b)",
    },
    BuiltinFn {
        name: "gib",
        runtime_fn: "gib",
        min_arity: 0,
        max_arity: 1,
        shape: BuiltinShape::Optional,
        hint: "gib() or gib(\"prompt\")",
    },
    BuiltinFn {
        name: "set",
        runtime_fn: "to_set",
        min_arity: 0,
        max_arity: 1,
        shape: BuiltinShape::Optional,
        hint: "set() or set(items)",
    },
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
    fn arity_phrase_matches_diagnostic_wording() {
        assert_eq!(builtin("len").unwrap().arity_phrase(), "1 argument");
        assert_eq!(builtin("range").unwrap().arity_phrase(), "1 or 2 arguments");
    }

    #[test]
    fn accepts_reflects_declared_arities() {
        let range = builtin("range").unwrap();
        assert!(range.accepts(1));
        assert!(range.accepts(2));
        assert!(!range.accepts(3));
        assert!(!range.accepts(0));

        let len = builtin("len").unwrap();
        assert!(len.accepts(1));
        assert!(!len.accepts(2));
        assert_eq!(builtin("gib").unwrap().arity_range(), (0, 1));
    }
}
