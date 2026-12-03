//! The compiler-side view of the standard library: the modules a `so` import can
//! name, their members, and the `doge-runtime` function each member wires to.
//! Mirrors the runtime `stdlib` (like [`crate::builtins`] mirrors the builtin
//! functions): a member here must have a matching `{module}_{member}` function
//! there and a wrapper in the runtime's `natives` registry.

/// One callable member of a module: its arity, the runtime function a call emits,
/// and the call-shape hint shown in arity diagnostics. `arity` is the required
/// positional-argument count; `optional == true` allows exactly one extra trailing
/// argument, so the accepted range is `arity..=arity + 1` (an omitted trailing
/// argument reaches the runtime function as `Value::None`).
pub struct ModuleFn {
    pub name: &'static str,
    pub arity: usize,
    pub optional: bool,
    pub runtime_fn: &'static str,
    pub hint: &'static str,
}

impl ModuleFn {
    /// The largest argument count this member accepts.
    pub fn max_arity(&self) -> usize {
        self.arity + self.optional as usize
    }

    /// The accepted argument counts as `(min, max)`.
    pub fn arity_range(&self) -> (usize, usize) {
        (self.arity, self.max_arity())
    }
}

/// One importable module: its name, its function members, and its constant
/// members (each a name paired with the runtime function that returns its value).
pub struct Module {
    pub name: &'static str,
    pub funcs: &'static [ModuleFn],
    pub consts: &'static [(&'static str, &'static str)],
}

impl Module {
    /// The function member `name`, if this module has one.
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

    /// Every member name, comma-joined, for the "unknown member" hint.
    pub fn members(&self) -> String {
        let mut names: Vec<&str> = self.funcs.iter().map(|f| f.name).collect();
        names.extend(self.consts.iter().map(|(n, _)| *n));
        names.join(", ")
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

/// The module named `name`, if it exists.
pub fn module(name: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.name == name)
}

/// The comma-joined list of module names, for the "no such module" hint.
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
/// parameter after `;` is an optional trailing one.
macro_rules! member {
    ($module:ident . $name:ident ( $($param:tt),* )) => {
        ModuleFn {
            name: stringify!($name),
            arity: count(&[$(stringify!($param)),*]),
            optional: false,
            runtime_fn: concat!(stringify!($module), "_", stringify!($name)),
            hint: concat!(
                stringify!($module), ".", stringify!($name), "(", stringify!($($param),*), ")"
            ),
        }
    };
    ($module:ident . $name:ident ( $($param:tt),* ; $opt:tt )) => {
        ModuleFn {
            optional: true,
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
            member!(nerd.round(x)),
            member!(nerd.min(a, b)),
            member!(nerd.max(a, b)),
            member!(nerd.pow(base, exponent)),
        ],
        consts: &[("pi", "nerd_pi"), ("e", "nerd_e")],
    },
    Module {
        name: "strings",
        funcs: &[
            member!(strings.beeg(s)),
            member!(strings.smoll(s)),
            member!(strings.trim(s)),
            member!(strings.split(s, sep)),
            member!(strings.join(parts, sep)),
            member!(strings.contains(s, needle)),
            member!(strings.index(s, sub)),
            member!(strings.replace(s, from, to)),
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
        funcs: &[member!(env.args()), member!(env.get(name))],
        consts: &[],
    },
    Module {
        name: "howl",
        funcs: &[
            member!(howl.listen(host, port)),
            member!(howl.connect(host, port)),
            member!(howl.accept(listener)),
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
            member!(pack.sniff(bowl)),
        ],
        consts: &[],
    },
    Module {
        name: "chase",
        funcs: &[member!(chase.run(cmd, args, stdin))],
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
            member!(crypto.hmac_sha256(key, data)),
            member!(crypto.token(n)),
            member!(crypto.same(a, b)),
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
    fn zoom_is_wired_to_the_special_cased_runtime_fn() {
        let zoom = module("pack").and_then(|m| m.func("zoom")).unwrap();
        assert_eq!(zoom.runtime_fn, PACK_ZOOM_RUNTIME_FN);
        assert_eq!((zoom.arity, zoom.hint), (2, "pack.zoom(f, [args])"));
    }
}
