//! The one registry of natives: every builtin and stdlib module function as a
//! slice-taking wrapper, keyed by the runtime-function name the compiler's
//! `BUILTINS`/`MODULES` tables give it. A function value or an interpreted call
//! reaches a native through [`call_native`], which checks the count against the
//! compiler table's range; each wrapper then spreads the slice into its typed
//! function, padding an omitted optional trailing argument with `none`.

use crate::error::{DogeError, DogeResult};
use crate::functions::function_arity_error;
use crate::pack::{Packed, PupEntry};
use crate::value::Value;

/// A native called with its arguments as a slice.
pub type NativeFn = fn(&[Value]) -> DogeResult<Value>;

const NONE: &Value = &Value::None;

/// Call the native `name` (as the user wrote it, e.g. `nerd.round`) through `f`
/// when `args` fits `min..=max`, or raise the indirect-call arity error.
pub fn call_native(
    name: &str,
    min: usize,
    max: usize,
    args: &[Value],
    f: impl FnOnce(&[Value]) -> DogeResult<Value>,
) -> DogeResult<Value> {
    if args.len() < min || args.len() > max {
        return Err(function_arity_error(name, min, Some(max), args.len()));
    }
    f(args)
}

/// `args` as exactly `N` references, the last `N - required` of them optional
/// and read as `none` when omitted.
fn spread<'a, const N: usize>(
    runtime_fn: &str,
    args: &'a [Value],
    required: usize,
) -> DogeResult<[&'a Value; N]> {
    if args.len() < required || args.len() > N {
        return Err(miscounted(runtime_fn, args.len()));
    }
    Ok(std::array::from_fn(|i| args.get(i).unwrap_or(NONE)))
}

/// A wrapper handed a count outside its range: [`call_native`] rules that out,
/// so reaching this is an engine bug, still raised as a catchable error.
fn miscounted(runtime_fn: &str, got: usize) -> DogeError {
    DogeError::type_error(format!(
        "doge bug: the native {runtime_fn} cannot take an argument count of {got}"
    ))
}

const fn count(names: &[&str]) -> usize {
    names.len()
}

macro_rules! natives {
    (
        fns { $($name:ident($($arg:ident),* $(; $opt:ident)?);)* }
        custom { $($custom:ident;)* }
        consts { $($konst:ident;)* }
    ) => {
        $(
            pub fn $name(args: &[Value]) -> DogeResult<Value> {
                let required = count(&[$(stringify!($arg)),*]);
                let [$($arg,)* $($opt)?] = spread(stringify!($name), args, required)?;
                crate::$name($($arg,)* $($opt)?)
            }
        )*

        /// The wrapper for the runtime function `runtime_fn`, if it is a native.
        pub fn native(runtime_fn: &str) -> Option<NativeFn> {
            Some(match runtime_fn {
                $(stringify!($name) => $name,)*
                $(stringify!($custom) => $custom,)*
                _ => return None,
            })
        }

        /// The value of the module constant whose runtime function is `runtime_fn`.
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
        to_int(x);
        to_float(x);
        to_bytes(x);
        to_decimal(x);
        nerd_abs(x);
        nerd_sqrt(x);
        nerd_floor(x);
        nerd_ceil(x);
        nerd_round(x);
        nerd_min(a, b);
        nerd_max(a, b);
        nerd_pow(base, exponent);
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
        howl_listen(host, port);
        howl_connect(host, port);
        howl_accept(listener);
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
        pack_sniff(bowl);
        chase_run(cmd, args, stdin);
        roll_seed(n);
        roll_int(low, high);
        roll_float();
        roll_choice(list);
        roll_shuffle(list);
        roll_sample(list, k);
        crypto_sha256(data);
        crypto_hmac_sha256(key, data);
        crypto_token(n);
        crypto_same(a, b);
    }
    custom {
        to_str;
        range;
        gib;
    }
    consts {
        nerd_pi;
        nerd_e;
    }
}

pub fn to_str(args: &[Value]) -> DogeResult<Value> {
    let [x] = spread("to_str", args, 1)?;
    Ok(crate::to_str(x))
}

/// `range(n)` counts from zero; `range(a, b)` from `a`.
pub fn range(args: &[Value]) -> DogeResult<Value> {
    match args {
        [end] => crate::range(&Value::int(0), end),
        [start, end] => crate::range(start, end),
        _ => Err(miscounted("range", args.len())),
    }
}

/// `gib()` reads a line; `gib(prompt)` prints the prompt first.
pub fn gib(args: &[Value]) -> DogeResult<Value> {
    match args {
        [] => crate::gib(None),
        [prompt] => crate::gib(Some(prompt)),
        _ => Err(miscounted("gib", args.len())),
    }
}

/// `pack.zoom` as a function value: it also needs the generated pup trampoline
/// and a globals snapshot, so it is not a plain [`NativeFn`].
pub fn pack_zoom(entry: PupEntry, globals: Packed, args: &[Value]) -> DogeResult<Value> {
    let [f, job] = spread("pack_zoom", args, 2)?;
    crate::pack_zoom(entry, globals, f, job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_native_checks_the_range_before_calling() {
        let err = call_native("nerd.round", 1, 1, &[], nerd_round).unwrap_err();
        assert_eq!(err.message, "nerd.round takes 1 argument, got 0");
        let err = call_native("range", 1, 2, &vec![Value::int(1); 3], range).unwrap_err();
        assert_eq!(err.message, "range takes 1 or 2 arguments, got 3");
        let ok = call_native("range", 1, 2, &[Value::int(2)], range).unwrap();
        assert_eq!(ok.to_string(), "[0, 1]");
    }

    #[test]
    fn an_omitted_optional_argument_reads_as_none() {
        let args = [Value::int(1)];
        let [text, opts] = spread::<2>("json_parse", &args, 1).unwrap();
        assert_eq!(text.to_string(), "1");
        assert!(matches!(opts, Value::None));
    }

    #[test]
    fn a_miscounted_wrapper_errors_instead_of_panicking() {
        let err = nerd_min(&[Value::int(1)]).unwrap_err();
        assert_eq!(
            err.message,
            "doge bug: the native nerd_min cannot take an argument count of 1"
        );
        assert!(gib(&[Value::int(1), Value::int(2)]).is_err());
        assert!(range(&[]).is_err());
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
