//! Wrappers are keyed by the runtime-function name the compiler's
//! `BUILTINS`/`MODULES` tables give. [`call_native`] binds the arguments to the
//! compiler table's parameters; each wrapper then pads an omitted optional
//! trailing argument with `none`.

use crate::bind::{CallArgs, Signature};
use crate::error::DogeResult;
use crate::functions::Engine;
use crate::pack::PupEntry;
use crate::value::Value;
use crate::zoom::ZoomTable;

pub type NativeFn = fn(&[Value]) -> DogeResult<Value>;

pub type EngineFn = fn(&[Value], &mut dyn Engine) -> DogeResult<Value>;

const NONE: &Value = &Value::None;

/// `name` is as the user wrote it, e.g. `nerd.round`; `signature` is the
/// compiler table's entry. Keyword arguments bind to the optional parameters,
/// and `f` gets the arguments in parameter order.
pub fn call_native(
    name: &str,
    signature: &Signature,
    args: CallArgs,
    f: impl FnOnce(&[Value]) -> DogeResult<Value>,
) -> DogeResult<Value> {
    let args = if args.keywords.is_empty() {
        let got = args.positional.len();
        if got < signature.required || signature.max().is_some_and(|max| got > max) {
            return Err(signature.arity_error(name, got));
        }
        args.positional
    } else {
        signature.bind(name, args)?.into_positional()
    };
    f(&args)
}

/// The last `N - required` slots read as `none` when omitted.
fn spread<'a, const N: usize>(
    runtime_fn: &str,
    args: &'a [Value],
    required: usize,
) -> [&'a Value; N] {
    if args.len() < required || args.len() > N {
        miscounted(runtime_fn, args.len());
    }
    std::array::from_fn(|i| args.get(i).unwrap_or(NONE))
}

/// [`call_native`] rules this out.
#[expect(
    clippy::panic,
    reason = "call_native checks the count first, so this is a compiler bug the panic hook reports"
)]
fn miscounted(runtime_fn: &str, got: usize) -> ! {
    panic!("compiler bug: the native {runtime_fn} cannot take an argument count of {got}")
}

const fn count(names: &[&str]) -> usize {
    names.len()
}

/// A parameter after `;` is optional. An `engine` wrapper also takes the
/// [`Engine`] running it.
macro_rules! natives {
    (
        fns { $($name:ident($($arg:ident),* $(; $($opt:ident),*)?);)* }
        engine { $($engine_fn:ident($($e_arg:ident),* $(; $($e_opt:ident),*)?);)* }
        custom { $($custom:ident;)* }
        consts { $($konst:ident;)* }
    ) => {
        $(
            pub fn $name(args: &[Value]) -> DogeResult<Value> {
                let required = count(&[$(stringify!($arg)),*]);
                let [$($arg,)* $($($opt,)*)?] = spread(stringify!($name), args, required);
                crate::$name($($arg,)* $($($opt,)*)?)
            }
        )*

        $(
            pub fn $engine_fn(args: &[Value], engine: &mut dyn Engine) -> DogeResult<Value> {
                let required = count(&[$(stringify!($e_arg)),*]);
                let [$($e_arg,)* $($($e_opt,)*)?] = spread(stringify!($engine_fn), args, required);
                crate::$engine_fn($($e_arg,)* $($($e_opt,)*)? engine)
            }
        )*

        pub fn native(runtime_fn: &str) -> Option<NativeFn> {
            Some(match runtime_fn {
                $(stringify!($name) => $name,)*
                $(stringify!($custom) => $custom,)*
                _ => return None,
            })
        }

        /// The natives that need the [`Engine`] running them.
        pub fn engine_native(runtime_fn: &str) -> Option<EngineFn> {
            Some(match runtime_fn {
                $(stringify!($engine_fn) => $engine_fn,)*
                _ => return None,
            })
        }

        pub fn module_const(runtime_fn: &str) -> Option<Value> {
            match runtime_fn {
                $(stringify!($konst) => Some(crate::$konst()),)*
                _ => None,
            }
        }
    };
}

natives! {
    fns {
        len(x);
        to_int(x; base);
        to_float(x);
        to_bytes(x);
        to_char(n);
        to_decimal(x);
        sum(items);
        enumerate(items; start);
        nerd_abs(x);
        nerd_sqrt(x);
        nerd_floor(x);
        nerd_ceil(x);
        nerd_round(x; digits);
        nerd_min(a, b);
        nerd_max(a, b);
        nerd_pow(base, exponent);
        nerd_log(x; base);
        nerd_exp(x);
        nerd_sin(x);
        nerd_cos(x);
        nerd_tan(x);
        nerd_asin(x);
        nerd_acos(x);
        nerd_atan(x);
        nerd_atan2(y, x);
        nerd_isnan(x);
        nerd_isinf(x);
        strings_beeg(s);
        strings_smoll(s);
        strings_trim(s);
        strings_split(s, sep);
        strings_join(parts, sep);
        strings_contains(s, needle);
        strings_index(s, sub);
        strings_replace(s, from, to);
        hunt_test(pat, text);
        hunt_find(pat, text);
        hunt_find_all(pat, text);
        hunt_groups(pat, text);
        hunt_replace(pat, text, repl);
        fetch_read(path);
        fetch_write(path, text);
        fetch_append(path, text);
        fetch_read_bytes(path);
        fetch_write_bytes(path, bytes);
        fetch_exists(path);
        fetch_delete(path);
        fetch_list(path);
        fetch_make_dir(path);
        fetch_remove_dir(path);
        fetch_rename(from, to);
        fetch_copy(from, to);
        fetch_stat(path);
        fetch_join(a, b);
        fetch_basename(path);
        fetch_ext(path);
        env_args();
        env_get(name);
        env_exit(; code);
        env_whine(x);
        env_slurp();
        howl_listen(host, port);
        howl_connect(host, port; secs);
        howl_accept(listener; secs);
        howl_port(sock);
        howl_peer(sock);
        howl_send(conn, text);
        howl_send_bytes(conn, bytes);
        howl_recv(conn, max_bytes);
        howl_recv_bytes(conn, max_bytes);
        howl_recv_line(conn; max_bytes);
        howl_close(sock);
        howl_set_timeout(conn, secs);
        howl_get(url);
        howl_post(url, body);
        howl_request(method, url; opts);
        json_parse(text; opts);
        json_emit(value);
        dson_parse(text);
        dson_emit(value);
        nap_now();
        nap_mono();
        nap_rest(seconds);
        nap_stamp(secs; zone);
        nap_offset(secs, zone);
        nap_parse(text);
        pack_fetch(pup);
        pack_bowl();
        pack_drop(bowl, value);
        pack_sniff(bowl; seconds);
        pack_close(bowl);
        chase_run(cmd, args, stdin; opts);
        roll_seed(n);
        roll_int(low, high);
        roll_float();
        roll_choice(list);
        roll_shuffle(list);
        roll_sample(list, k);
        crypto_sha256(data);
        crypto_sha512(data);
        crypto_hmac_sha256(key, data);
        crypto_token(n);
        crypto_same(a, b);
        crypto_hash_password(password);
        crypto_verify_password(password, hash);
    }
    engine {
        sorted(items; key, reverse);
        min(items; key);
        max(items; key);
        isa(x, class);
    }
    custom {
        to_str;
        type_of;
        range;
        gib;
        to_set;
        to_list;
        zip;
    }
    consts {
        nerd_pi;
        nerd_e;
        nerd_inf;
        nerd_nan;
    }
}

pub fn to_str(args: &[Value]) -> DogeResult<Value> {
    let [x] = spread("to_str", args, 1);
    Ok(crate::to_str(x))
}

pub fn type_of(args: &[Value]) -> DogeResult<Value> {
    let [x] = spread("type_of", args, 1);
    Ok(crate::type_of(x))
}

pub fn range(args: &[Value]) -> DogeResult<Value> {
    let one = Value::int(1);
    match args {
        [stop] => crate::range(&Value::int(0), stop, &one),
        [start, stop] => crate::range(start, stop, &one),
        [start, stop, step] => crate::range(start, stop, step),
        _ => miscounted("range", args.len()),
    }
}

pub fn zip(args: &[Value]) -> DogeResult<Value> {
    crate::zip(args)
}

pub fn to_list(args: &[Value]) -> DogeResult<Value> {
    optional("to_list", args, crate::to_list)
}

pub fn gib(args: &[Value]) -> DogeResult<Value> {
    optional("gib", args, crate::gib)
}

pub fn to_set(args: &[Value]) -> DogeResult<Value> {
    optional("to_set", args, crate::to_set)
}

/// A builtin with one optional argument, which an omitted one tells apart from
/// a passed `none`.
fn optional(
    runtime_fn: &str,
    args: &[Value],
    f: fn(Option<&Value>) -> DogeResult<Value>,
) -> DogeResult<Value> {
    match args {
        [] => f(None),
        [x] => f(Some(x)),
        _ => miscounted(runtime_fn, args.len()),
    }
}

/// Not a plain [`NativeFn`]: it also needs the pup trampoline and what it
/// needs to copy the reachable globals.
pub fn pack_zoom(
    entry: PupEntry,
    table: &ZoomTable,
    globals: &[Option<Value>],
    args: &[Value],
) -> DogeResult<Value> {
    let [f, job] = spread("pack_zoom", args, 2);
    crate::pack_zoom(entry, table, globals, f, job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_native_checks_the_range_before_calling() {
        let round = Signature::native(&["x"], 1);
        let err = call_native("nerd.round", &round, CallArgs::default(), nerd_round).unwrap_err();
        assert_eq!(err.message, "nerd.round takes 1 argument, got 0");
        let range_sig = Signature::native(&["start", "stop", "step"], 1);
        let args = vec![Value::int(1); 4].into();
        let err = call_native("range", &range_sig, args, range).unwrap_err();
        assert_eq!(err.message, "range takes 1 to 3 arguments, got 4");
        let ok = call_native("range", &range_sig, vec![Value::int(2)].into(), range).unwrap();
        assert_eq!(ok.to_string(), "range(0, 2)");
    }

    #[test]
    fn call_native_binds_keywords_to_optional_parameters() {
        let sig = Signature::native(&["thing", "base"], 1);
        let args = CallArgs::keyed(vec![Value::str("ff")], vec![("base", Value::int(16))]);
        let ok = call_native("int", &sig, args, to_int).unwrap();
        assert_eq!(ok.to_string(), "255");
        let args = CallArgs::keyed(Vec::new(), vec![("thing", Value::str("1"))]);
        let err = call_native("int", &sig, args, to_int).unwrap_err();
        assert_eq!(err.message, "int takes thing by position, not by keyword");
        let zip_sig = Signature::named(&[], 0, Some("items"));
        let args = CallArgs::keyed(Vec::new(), vec![("items", Value::None)]);
        let err = call_native("zip", &zip_sig, args, zip).unwrap_err();
        assert_eq!(
            err.message,
            "items is the many parameter and cannot be given by keyword"
        );
    }

    #[test]
    fn an_omitted_optional_argument_reads_as_none() {
        let args = [Value::int(1)];
        let [text, opts] = spread::<2>("json_parse", &args, 1);
        assert_eq!(text.to_string(), "1");
        assert!(matches!(opts, Value::None));
    }

    #[test]
    #[should_panic(
        expected = "compiler bug: the native nerd_min cannot take an argument count of 1"
    )]
    fn a_miscounted_wrapper_is_a_compiler_bug() {
        let _ = nerd_min(&[Value::int(1)]);
    }

    #[test]
    #[should_panic(expected = "compiler bug: the native range cannot take an argument count of 0")]
    fn a_miscounted_custom_wrapper_is_a_compiler_bug() {
        let _ = range(&[]);
    }

    #[test]
    fn constants_resolve() {
        assert_eq!(
            module_const("nerd_pi").map(|v| v.to_string()),
            Some(std::f64::consts::PI.to_string())
        );
        assert!(module_const("nope").is_none());
    }
}
