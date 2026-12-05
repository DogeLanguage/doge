//! The compiler-side view of the standard library. Every member here must have a
//! matching `{module}_{member}` function in the runtime `stdlib` and a wrapper in
//! the runtime's `natives` registry.

use crate::builtins::NativeSignature;

/// One callable member of a module; `hint` is the call shape shown in arity
/// diagnostics. `params` names its parameters, the first `arity` required and
/// given by position only; an optional one after them may also be given by
/// name, and reaches the runtime function as `Value::None` when omitted.
pub struct ModuleFn {
    pub name: &'static str,
    pub arity: usize,
    pub params: &'static [&'static str],
    pub runtime_fn: &'static str,
    pub hint: &'static str,
    /// What replaces a deprecated member; a call to one is a warning that
    /// rewrites it.
    pub successor: Option<Successor>,
    /// Whether the runtime function takes the engine running it, as `env.whine`
    /// does to show an object through its `show` hook.
    pub engine: bool,
}

/// The form a deprecated member's call is rewritten to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Successor {
    /// The first argument becomes the receiver of this method and the rest its
    /// arguments: `strings.beeg(s)` is `s.upper()`.
    Method(&'static str),
    /// [`Successor::Method`] whose result differs in one case, so the rewrite is
    /// only shown, never applied: the note says how.
    MethodExcept(&'static str, &'static str),
    /// `strings.contains(s, sub)` is `sub in s`.
    In,
    /// The arguments become one List for this builtin: `nerd.min(a, b)` is
    /// `min([a, b])`.
    Builtin(&'static str),
}

impl ModuleFn {
    pub fn max_arity(&self) -> usize {
        self.params.len()
    }

    pub fn signature(&self) -> NativeSignature {
        NativeSignature {
            hint: Some(self.hint),
            ..NativeSignature::native(self.params, self.arity)
        }
    }

    pub fn arity_range(&self) -> (usize, usize) {
        (self.arity, self.max_arity())
    }
}

/// One importable module. Each constant member pairs its name with the runtime
/// function that returns its value.
pub struct Module {
    pub name: &'static str,
    pub funcs: &'static [ModuleFn],
    pub consts: &'static [(&'static str, &'static str)],
}

impl Module {
    pub fn func(&self, name: &str) -> Option<&'static ModuleFn> {
        self.funcs.iter().find(|f| f.name == name)
    }

    /// The runtime function returning the constant member `name`, if this module
    /// has one.
    pub fn const_fn(&self, name: &str) -> Option<&'static str> {
        self.consts
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, runtime_fn)| *runtime_fn)
    }

    /// Every member name: the functions, then the constants.
    pub fn member_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.funcs
            .iter()
            .map(|f| f.name)
            .chain(self.consts.iter().map(|(n, _)| *n))
    }

    /// Every member name, comma-joined, for the "unknown member" hint.
    pub fn members(&self) -> String {
        self.member_names().collect::<Vec<_>>().join(", ")
    }

    /// The first member name, for hints that show one example call/value.
    pub fn first_member(&self) -> &'static str {
        self.funcs
            .first()
            .map(|f| f.name)
            .or_else(|| self.consts.first().map(|(n, _)| *n))
            .unwrap_or("")
    }
}

/// The runtime function `pack.zoom` maps to. Both engines special-case it: the
/// compiler hands it the pup trampoline plus a globals snapshot, and the
/// interpreter routes it to its own thread-spawning path instead of the generic
/// native dispatch.
pub const PACK_ZOOM_RUNTIME_FN: &str = "pack_zoom";

pub fn module(name: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.name == name)
}

pub(crate) fn module_names() -> String {
    MODULES
        .iter()
        .map(|m| m.name)
        .collect::<Vec<_>>()
        .join(", ")
}

const fn count(params: &[&str]) -> usize {
    params.len()
}

/// `member!(nerd.pow(base, exponent))` is the member `pow` of `nerd`, taking two
/// arguments, wired to `nerd_pow`, with the hint `nerd.pow(base, exponent)`. A
/// parameter after `;` is an optional trailing one, and a [`Successor`] after
/// `=>` marks the member deprecated.
macro_rules! member {
    ($module:ident . $name:ident ( ; $opt:tt )) => {
        ModuleFn {
            params: &[stringify!($opt)],
            hint: concat!(
                stringify!($module), ".", stringify!($name), "() or ",
                stringify!($module), ".", stringify!($name), "(", stringify!($opt), ")"
            ),
            ..member!($module.$name())
        }
    };
    ($module:ident . $name:ident ( $($param:tt),* )) => {
        ModuleFn {
            name: stringify!($name),
            arity: count(&[$(stringify!($param)),*]),
            params: &[$(stringify!($param)),*],
            runtime_fn: concat!(stringify!($module), "_", stringify!($name)),
            hint: concat!(
                stringify!($module), ".", stringify!($name), "(", stringify!($($param),*), ")"
            ),
            successor: None,
            engine: false,
        }
    };
    ($module:ident . $name:ident ( $($param:tt),* ) => $successor:expr) => {
        ModuleFn {
            successor: Some($successor),
            ..member!($module.$name($($param),*))
        }
    };
    ($module:ident . $name:ident ( $($param:tt),* ; $opt:tt )) => {
        ModuleFn {
            params: &[$(stringify!($param),)* stringify!($opt)],
            hint: concat!(
                stringify!($module), ".", stringify!($name), "(", stringify!($($param),*), ") or ",
                stringify!($module), ".", stringify!($name), "(", stringify!($($param,)* $opt), ")"
            ),
            ..member!($module.$name($($param),*))
        }
    };
}

pub const MODULES: &[Module] = &[
    Module {
        name: "nerd",
        funcs: &[
            member!(nerd.abs(x)),
            member!(nerd.sqrt(x)),
            member!(nerd.floor(x)),
            member!(nerd.ceil(x)),
            member!(nerd.round(x; digits)),
            member!(nerd.min(a, b) => Successor::Builtin("min")),
            member!(nerd.max(a, b) => Successor::Builtin("max")),
            member!(nerd.pow(base, exponent)),
            member!(nerd.log(x; base)),
            member!(nerd.exp(x)),
            member!(nerd.sin(x)),
            member!(nerd.cos(x)),
            member!(nerd.tan(x)),
            member!(nerd.asin(x)),
            member!(nerd.acos(x)),
            member!(nerd.atan(x)),
            member!(nerd.atan2(y, x)),
            member!(nerd.isnan(x)),
            member!(nerd.isinf(x)),
        ],
        consts: &[
            ("pi", "nerd_pi"),
            ("e", "nerd_e"),
            ("inf", "nerd_inf"),
            ("nan", "nerd_nan"),
        ],
    },
    Module {
        name: "strings",
        funcs: &[
            member!(strings.beeg(s) => Successor::Method("upper")),
            member!(strings.smoll(s) => Successor::Method("lower")),
            member!(strings.trim(s) => Successor::Method("trim")),
            member!(strings.split(s, sep) => Successor::Method("split")),
            member!(strings.join(parts, sep) => Successor::Method("join")),
            member!(strings.contains(s, needle) => Successor::In),
            member!(strings.index(s, sub) => Successor::MethodExcept(
                "index_of",
                "index_of gives none, not -1, when the text is absent"
            )),
            member!(strings.replace(s, from, to) => Successor::Method("replace")),
        ],
        consts: &[],
    },
    Module {
        name: "hunt",
        funcs: &[
            member!(hunt.test(pat, text)),
            member!(hunt.find(pat, text)),
            member!(hunt.find_all(pat, text)),
            member!(hunt.groups(pat, text)),
            member!(hunt.replace(pat, text, repl)),
        ],
        consts: &[],
    },
    Module {
        name: "fetch",
        funcs: &[
            member!(fetch.read(path)),
            member!(fetch.write(path, text)),
            member!(fetch.append(path, text)),
            member!(fetch.read_bytes(path)),
            member!(fetch.write_bytes(path, bytes)),
            member!(fetch.exists(path)),
            member!(fetch.delete(path)),
            member!(fetch.list(path)),
            member!(fetch.make_dir(path)),
            member!(fetch.remove_dir(path)),
            member!(fetch.rename(from, to)),
            member!(fetch.copy(from, to)),
            member!(fetch.stat(path)),
            member!(fetch.join(a, b)),
            member!(fetch.basename(path)),
            member!(fetch.ext(path)),
        ],
        consts: &[],
    },
    Module {
        name: "env",
        funcs: &[
            member!(env.args()),
            member!(env.get(name)),
            member!(env.exit(; code)),
            ModuleFn {
                engine: true,
                ..member!(env.whine(x))
            },
            member!(env.slurp()),
        ],
        consts: &[],
    },
    Module {
        name: "howl",
        funcs: &[
            member!(howl.listen(host, port)),
            member!(howl.connect(host, port; secs)),
            member!(howl.accept(listener; secs)),
            member!(howl.port(sock)),
            member!(howl.peer(sock)),
            member!(howl.send(conn, text)),
            member!(howl.send_bytes(conn, bytes)),
            member!(howl.recv(conn, max_bytes)),
            member!(howl.recv_bytes(conn, max_bytes)),
            member!(howl.recv_line(conn; max_bytes)),
            member!(howl.close(sock)),
            member!(howl.set_timeout(conn, secs)),
            member!(howl.get(url)),
            member!(howl.post(url, body)),
            member!(howl.request(method, url; opts)),
        ],
        consts: &[],
    },
    Module {
        name: "json",
        funcs: &[member!(json.parse(text; opts)), member!(json.emit(value))],
        consts: &[],
    },
    Module {
        name: "dson",
        funcs: &[member!(dson.parse(text)), member!(dson.emit(value))],
        consts: &[],
    },
    Module {
        name: "nap",
        funcs: &[
            member!(nap.now()),
            member!(nap.mono()),
            member!(nap.rest(seconds)),
            member!(nap.stamp(secs; zone)),
            member!(nap.offset(secs, zone)),
            member!(nap.parse(text)),
        ],
        consts: &[],
    },
    Module {
        name: "pack",
        funcs: &[
            // Codegen also hands `zoom` the pup trampoline and a globals snapshot.
            member!(pack.zoom(f, [args])),
            member!(pack.fetch(pup)),
            member!(pack.bowl()),
            member!(pack.drop(bowl, value)),
            member!(pack.sniff(bowl; secs)),
            member!(pack.close(bowl)),
        ],
        consts: &[],
    },
    Module {
        name: "chase",
        funcs: &[member!(chase.run(cmd, args, stdin; opts))],
        consts: &[],
    },
    Module {
        name: "roll",
        funcs: &[
            member!(roll.seed(n)),
            member!(roll.int(low, high)),
            member!(roll.float()),
            member!(roll.choice(list)),
            member!(roll.shuffle(list)),
            member!(roll.sample(list, k)),
        ],
        consts: &[],
    },
    Module {
        name: "crypto",
        funcs: &[
            member!(crypto.sha256(data)),
            member!(crypto.sha512(data)),
            member!(crypto.hmac_sha256(key, data)),
            member!(crypto.token(n)),
            member!(crypto.same(a, b)),
            member!(crypto.hash_password(password)),
            member!(crypto.verify_password(password, hash)),
        ],
        consts: &[],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_derives_arity_runtime_fn_and_hint() {
        let pow = module("nerd").and_then(|m| m.func("pow")).unwrap();
        assert_eq!((pow.name, pow.runtime_fn), ("pow", "nerd_pow"));
        assert_eq!(pow.arity_range(), (2, 2));
        assert_eq!(pow.hint, "nerd.pow(base, exponent)");
        let args = module("env").and_then(|m| m.func("args")).unwrap();
        assert_eq!((args.arity_range(), args.hint), ((0, 0), "env.args()"));
    }

    #[test]
    fn an_optional_member_accepts_one_more_and_shows_both_forms() {
        let request = module("howl").and_then(|m| m.func("request")).unwrap();
        assert_eq!(request.arity_range(), (2, 3));
        assert_eq!(
            request.hint,
            "howl.request(method, url) or howl.request(method, url, opts)"
        );
    }

    #[test]
    fn every_strings_member_is_deprecated() {
        let strings = module("strings").unwrap();
        assert!(strings.funcs.iter().all(|func| func.successor.is_some()));
        assert!(module("nerd")
            .unwrap()
            .func("sqrt")
            .unwrap()
            .successor
            .is_none());
        let beeg = module("strings").and_then(|m| m.func("beeg")).unwrap();
        assert_eq!(beeg.successor, Some(Successor::Method("upper")));
        assert_eq!(beeg.hint, "strings.beeg(s)");
    }

    #[test]
    fn zoom_is_wired_to_the_special_cased_runtime_fn() {
        let zoom = module("pack").and_then(|m| m.func("zoom")).unwrap();
        assert_eq!(zoom.runtime_fn, PACK_ZOOM_RUNTIME_FN);
        assert_eq!((zoom.arity, zoom.hint), (2, "pack.zoom(f, [args])"));
    }
}
