//! The runtime's error messages and fix hints, recorded by calling each builtin, stdlib function, collection
//! method, and operator over a grid of sample values. The committed snapshot makes every message
//! change a reviewed diff.

use std::collections::BTreeSet;
use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::OnceLock;

use doge_compiler::{NativeSignature, BUILTINS, MODULES};
use doge_guards::repo::{path, read};
use doge_runtime::natives::{engine_native, native};
use doge_runtime::{
    add, attr_get, attr_set, bitand, bitnot, bitor, bitxor, builtin_method, call_native,
    callee_function, div, eq, floordiv, ge, gt, in_, index_get, index_set, iter_value, le, lt, mul,
    ne, neg, not_, not_in, pack_bowl, pow, rem, shl, shr, slice_get, sub, to_decimal, unpack_value,
    CallArgs, DogeError, DogeResult, Engine, OrderedMap, Signature, Value, METHOD_TABLES,
};

const SNAPSHOT_DIR: &str = "crates/doge-guards/snapshots/messages";
const BLESS_VAR: &str = "DOGE_BLESS";
const BLESS: &str = "DOGE_BLESS=1 cargo test -p doge-guards --test messages";
const SHOWN_LINES: usize = 12;
const OS_ERROR: &str = " (os error ";
const UNKNOWN_METHOD: &str = "nope";
const FIELDS: [&str; 2] = ["type", "nope"];

#[derive(Clone, Copy)]
struct Sample {
    name: &'static str,
    make: fn() -> Value,
}

const NONE: Sample = sample("none", || Value::None);
/// A keyword argument naming no parameter, shown as the call writes it.
const UNKNOWN_KEYWORD: Sample = sample("nope = none", || Value::None);

const fn sample(name: &'static str, make: fn() -> Value) -> Sample {
    Sample { name, make }
}

fn dict(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = OrderedMap::new();
    for (key, value) in pairs {
        map.insert(key.to_string(), value);
    }
    Value::dict(map)
}

fn set(items: Vec<Value>) -> Value {
    Value::set_from_items(items).expect("Ints and Strs are Set elements")
}

fn shibe() -> Value {
    Value::object(0, "Shibe")
}

/// One value per plain `Value` variant, plus an Object standing in for every opaque value
/// wherever two values meet.
const KINDS: &[Sample] = &[
    NONE,
    sample("true", || Value::Bool(true)),
    sample("3", || Value::int(3)),
    sample("2.5", || Value::Float(2.5)),
    sample("dec(\"1.5\")", || {
        to_decimal(&Value::str("1.5")).expect("1.5 is a decimal")
    }),
    sample("\"x\"", || Value::str("x")),
    sample("bytes([255])", || Value::bytes([255u8])),
    sample("[1]", || Value::list(vec![Value::int(1)])),
    sample("{a: 1}", || dict(vec![("a", Value::int(1))])),
    sample("{1}", || set(vec![Value::int(1)])),
    sample("Shibe()", shibe),
];

/// The other opaque variants. They take an Object's type-mismatch path in every operator and
/// argument check, so only one-value grids use them. A Socket and a Pup are left out: making one
/// opens an OS socket or starts a thread.
const OPAQUE: &[Sample] = &[
    sample("wag", || Value::function(0, "wag", Vec::new())),
    sample("Shibe", || Value::class(1, "Shibe")),
    sample("Shibe().wag", || Value::bound_method(shibe(), "wag")),
    sample("err", || {
        let raised = DogeError::value_error("much fail").at(doge_runtime::site(0, 1, 1, 1, 2, ""));
        doge_runtime::error_value(&raised, &[("main.doge", &[] as &[&str])][..])
    }),
    sample("pack.bowl()", || pack_bowl().expect("a bowl")),
];

/// The values whose messages differ from their variant's typical one.
const EDGES: &[Sample] = &[
    sample("0", || Value::int(0)),
    sample("-1", || Value::int(-1)),
    sample("2 ** 70", || Value::int_lit("1180591620717411303424")),
    sample("10 ** 400", || {
        Value::int_lit(&format!("1{}", "0".repeat(400)))
    }),
    sample("dec(\"1e400\")", || {
        to_decimal(&Value::str("1e400")).expect("1e400 is a decimal")
    }),
    sample("253402300800", || Value::int_lit("253402300800")),
    sample("-2.5", || Value::Float(-2.5)),
    sample("nan", || Value::Float(f64::NAN)),
    sample("inf", || Value::Float(f64::INFINITY)),
    sample("\"\"", || Value::str("")),
    sample("\"1e999\"", || Value::str("1e999")),
    sample("\"UTC\"", || Value::str("UTC")),
    sample("\"1very777\"", || Value::str("1very777")),
    sample("[]", || Value::list(Vec::new())),
    sample("{}", || dict(Vec::new())),
];

/// The pool for calls with three arguments, where the full grid would be too large; the dicts
/// reach `howl.request`'s option checks.
const NARROW: &[Sample] = &[
    NONE,
    sample("-1", || Value::int(-1)),
    sample("3", || Value::int(3)),
    sample("2.5", || Value::Float(2.5)),
    sample("\"x\"", || Value::str("x")),
    sample("\"GET\"", || Value::str("GET")),
    sample("[1]", || Value::list(vec![Value::int(1)])),
    sample("[\"a\"]", || Value::list(vec![Value::str("a")])),
    sample("{a: 1}", || dict(vec![("a", Value::int(1))])),
    sample("{headers: 1}", || dict(vec![("headers", Value::int(1))])),
    sample("{headers: {a: 1}}", || {
        dict(vec![("headers", dict(vec![("a", Value::int(1))]))])
    }),
    sample("{body: 1}", || dict(vec![("body", Value::int(1))])),
];

fn wide() -> Vec<Sample> {
    KINDS.iter().chain(OPAQUE).chain(EDGES).copied().collect()
}

fn pool(argc: usize) -> Vec<Sample> {
    match argc {
        0 | 1 => wide(),
        2 => KINDS.iter().chain(EDGES).copied().collect(),
        _ => NARROW.to_vec(),
    }
}

fn combos(argc: usize, pool: &[Sample]) -> Vec<Vec<Sample>> {
    (0..argc).fold(vec![Vec::new()], |prefixes, _| {
        prefixes
            .iter()
            .flat_map(|prefix| {
                pool.iter().map(move |sample| {
                    let mut combo = prefix.clone();
                    combo.push(*sample);
                    combo
                })
            })
            .collect()
    })
}

fn values(args: &[Sample]) -> Vec<Value> {
    args.iter().map(|sample| (sample.make)()).collect()
}

fn describe(callable: &str, args: &[Sample]) -> String {
    let names: Vec<&str> = args.iter().map(|sample| sample.name).collect();
    format!("{callable}({})", names.join(", "))
}

/// Every text this platform's OS gives for an error code, as the runtime shows it
/// (without the `(os error N)` tag). Windows system error codes stay below 16000.
fn os_texts() -> &'static BTreeSet<String> {
    static TEXTS: OnceLock<BTreeSet<String>> = OnceLock::new();
    TEXTS.get_or_init(|| {
        (0..16_000)
            .map(|code| {
                let text = std::io::Error::from_raw_os_error(code).to_string();
                match text.rfind(OS_ERROR) {
                    Some(tag) => text[..tag].to_string(),
                    None => text,
                }
            })
            .collect()
    })
}

/// The OS's own wording, after the message's last `": "`, varies by platform and libc.
fn portable(message: &str) -> String {
    match message.rfind(": ") {
        Some(at) if os_texts().contains(&message[at + 2..]) => {
            format!("{}<os error>", &message[..at + 2])
        }
        _ => message.to_string(),
    }
}

type Fill = fn(&mut Shard);

#[derive(Default)]
struct Shard {
    lines: Vec<String>,
    seen: BTreeSet<(String, String)>,
    panics: Vec<String>,
}

impl Shard {
    /// Keeps the first argument combination for each distinct `(callable, kind, message)`.
    fn call<T>(
        &mut self,
        callable: &str,
        args: &[Sample],
        run: impl FnOnce() -> Result<T, DogeError>,
    ) {
        let outcome = panic::catch_unwind(AssertUnwindSafe(run));
        let err = match outcome {
            Ok(Ok(_)) => return,
            Ok(Err(err)) => err,
            Err(_) => {
                self.panics.push(describe(callable, args));
                return;
            }
        };
        let message = portable(&err.message).replace('\n', "\\n");
        let mut reported = format!("{}: {message}", err.kind.as_str());
        if let Some(hint) = err.hint() {
            reported.push_str(&format!(" | such fix: {hint}"));
        }
        if self.seen.insert((callable.to_string(), reported.clone())) {
            self.lines
                .push(format!("{} {reported}", describe(callable, args)));
        }
    }

    fn text(&self) -> String {
        let mut text = self.lines.join("\n");
        text.push('\n');
        text
    }
}

fn operators(shard: &mut Shard) {
    type Unary = fn(&Value) -> doge_runtime::DogeResult;
    type Binary = fn(&Value, &Value) -> doge_runtime::DogeResult;
    let unary: &[(&str, Unary)] = &[("-", neg), ("not", not_), ("~", bitnot)];
    let binary: &[(&str, Binary)] = &[
        ("+", |a, b| add(a, b, &mut doge_runtime::NoHooks)),
        ("-", sub),
        ("*", mul),
        ("/", div),
        ("//", floordiv),
        ("%", rem),
        ("**", pow),
        ("&", bitand),
        ("|", bitor),
        ("^", bitxor),
        ("<<", shl),
        (">>", shr),
        ("==", |a, b| eq(a, b, &mut NoProgram)),
        ("!=", |a, b| ne(a, b, &mut NoProgram)),
        ("<", lt),
        ("<=", le),
        (">", gt),
        (">=", ge),
        ("in", |a, b| in_(a, b, &mut NoProgram)),
        ("not in", |a, b| not_in(a, b, &mut NoProgram)),
    ];
    for args in combos(1, &wide()) {
        for (op, f) in unary {
            shard.call(op, &args, || {
                let [x] = <[Value; 1]>::try_from(values(&args)).expect("one value");
                f(&x)
            });
        }
        let [x] = <[Value; 1]>::try_from(values(&args)).expect("one value");
        shard.call("callee", &args, || callee_function(&x));
        shard.call("for", &args, || iter_value(x.clone()));
        shard.call("a, b =", &args, || unpack_value(x.clone(), 2, false));
        shard.call("a, many rest =", &args, || unpack_value(x.clone(), 1, true));
        for field in FIELDS {
            shard.call(&format!(".{field}"), &args, || attr_get(&x, field));
            shard.call(&format!(".{field} ="), &args, || {
                attr_set(&x, field, Value::None)
            });
        }
    }
    for args in combos(2, &pool(2)) {
        for (op, f) in binary {
            let [l, r] = <[Value; 2]>::try_from(values(&args)).expect("two values");
            shard.call(op, &args, || f(&l, &r));
        }
        let [container, index] = <[Value; 2]>::try_from(values(&args)).expect("two values");
        shard.call("[]", &args, || index_get(&container, &index));
        shard.call("[] =", &args, || index_set(&container, &index, Value::None));
    }
    for args in combos(3, &pool(3)) {
        let [container, start, end] = <[Value; 3]>::try_from(values(&args)).expect("three values");
        shard.call("[::]", &args, || {
            slice_get(&container, &start, &end, &Value::None)
        });
    }
}

/// Runs a builtin that needs an engine without a program: it has no function to
/// call and no classes.
struct NoProgram;

impl Engine for NoProgram {
    fn call(&mut self, _: Value, _: Vec<Value>) -> DogeResult<Value> {
        Err(DogeError::type_error(
            "no function runs in the message guard",
        ))
    }

    fn inherits(&self, _: u32, _: u32) -> bool {
        false
    }

    fn has_method(&self, _: u32, _: &str) -> bool {
        false
    }
}

type Wrapper = Box<dyn Fn(&[Value]) -> DogeResult<Value>>;

/// Calls a native the way a function value does, so binding runs first. A
/// builtin taking any number of arguments is tried with up to two past its
/// minimum.
fn natives(shard: &mut Shard, name: &str, runtime_fn: &str, table: NativeSignature) {
    let call: Wrapper = match (native(runtime_fn), engine_native(runtime_fn)) {
        (Some(wrapper), _) => Box::new(wrapper),
        (None, Some(wrapper)) => Box::new(move |args| wrapper(args, &mut NoProgram)),
        (None, None) => return,
    };
    let signature = Signature {
        names: table.names,
        required: table.required,
        positional_only: table.positional_only,
        rest: table.rest,
        shape: table.hint,
    };
    let (min, max) = (table.required, table.max().unwrap_or(usize::MAX));
    let miscounts = [min.checked_sub(1), max.checked_add(1)];
    for argc in miscounts.into_iter().flatten() {
        let args = vec![NONE; argc];
        let vals = values(&args).into();
        shard.call(name, &args, || call_native(name, &signature, vals, &call));
    }
    let keyword = CallArgs::keyed(Vec::new(), vec![(UNKNOWN_METHOD, Value::None)]);
    shard.call(name, &[UNKNOWN_KEYWORD], || {
        call_native(name, &signature, keyword, &call)
    });
    for argc in min..=max.min(min + 2) {
        for args in combos(argc, &pool(argc)) {
            if !harmless(runtime_fn, &args) {
                continue;
            }
            let vals = values(&args).into();
            shard.call(name, &args, || call_native(name, &signature, vals, &call));
        }
    }
}

fn is_str(sample: &Sample) -> bool {
    matches!((sample.make)(), Value::Str(_))
}

fn number(sample: &Sample) -> Option<f64> {
    match (sample.make)() {
        value @ Value::Int(_) => value.to_string().parse().ok(),
        Value::Float(f) => Some(f),
        _ => None,
    }
}

/// Whether a call is sure to stay in this process and return at once. A combination that could
/// pass its argument checks and then sleep, open a socket, spawn a process, or read stdin is
/// left out.
fn harmless(runtime_fn: &str, args: &[Sample]) -> bool {
    match runtime_fn {
        "gib" => !args.first().is_none_or(is_str),
        "nap_rest" => !number(&args[0]).is_some_and(|secs| secs.is_finite() && secs >= 0.0),
        "howl_listen" | "howl_connect" => {
            let port = number(&args[1]).filter(|port| port.fract() == 0.0);
            !(is_str(&args[0]) && port.is_some_and(|port| (0.0..=65535.0).contains(&port)))
        }
        "howl_get" | "howl_post" => !(is_str(&args[0]) && url_like(&args[0])),
        "howl_request" => !(is_str(&args[1]) && url_like(&args[1])),
        "chase_run" => {
            let args_ok = match (args[1].make)() {
                Value::List(items) => items.borrow().iter().all(|v| matches!(v, Value::Str(_))),
                _ => false,
            };
            let stdin_ok = matches!((args[2].make)(), Value::Str(_) | Value::None);
            !(is_str(&args[0]) && args_ok && stdin_ok)
        }
        "pack_sniff" => !matches!((args[0].make)(), Value::Bowl(_)),
        "env_exit" => !args.first().is_none_or(|code| {
            number(code).is_some_and(|code| (0.0..=255.0).contains(&code) && code.fract() == 0.0)
                || matches!((code.make)(), Value::None)
        }),
        "env_slurp" | "env_whine" => false,
        _ => true,
    }
}

fn url_like(sample: &Sample) -> bool {
    (sample.make)().to_string().contains("://")
}

fn builtins(shard: &mut Shard) {
    for builtin in BUILTINS {
        natives(shard, builtin.name, builtin.runtime_fn, builtin.signature());
    }
}

fn stdlib(shard: &mut Shard) {
    for module in MODULES {
        for func in module.funcs {
            let name = format!("{}.{}", module.name, func.name);
            natives(shard, &name, func.runtime_fn, func.signature());
        }
    }
}

/// Two receivers per collection type: one with items and an empty one.
fn receivers(type_name: &str) -> [Sample; 2] {
    match type_name {
        "List" => [
            sample("[1, \"a\"]", || {
                Value::list(vec![Value::int(1), Value::str("a")])
            }),
            sample("[]", || Value::list(Vec::new())),
        ],
        "Dict" => [
            sample("{a: 1}", || dict(vec![("a", Value::int(1))])),
            sample("{}", || dict(Vec::new())),
        ],
        "Set" => [
            sample("{1, \"a\"}", || set(vec![Value::int(1), Value::str("a")])),
            sample("set()", || set(Vec::new())),
        ],
        "Bytes" => [
            sample("bytes([97, 98])", || Value::bytes(b"ab")),
            sample("bytes([])", || Value::bytes([0u8; 0])),
        ],
        "Str" => [
            sample("\"abc\"", || Value::str("abc")),
            sample("\"\"", || Value::str("")),
        ],
        other => panic!("METHOD_TABLES has a {other} table: give it receivers here"),
    }
}

/// An engine whose every function (a `sort` key) returns its first argument.
struct FirstArg;

impl Engine for FirstArg {
    fn call(&mut self, _: Value, args: Vec<Value>) -> DogeResult<Value> {
        Ok(args.into_iter().next().unwrap_or(Value::None))
    }

    fn inherits(&self, _: u32, _: u32) -> bool {
        false
    }

    fn has_method(&self, _: u32, _: &str) -> bool {
        false
    }
}

/// A method's function argument (a `sort` key) returns its first argument.
fn methods(shard: &mut Shard) {
    let mut first_arg = FirstArg;
    for (type_name, methods) in METHOD_TABLES {
        for recv in receivers(type_name) {
            for method in methods.iter().map(|method| method.name) {
                let callable = format!("{}.{method}", recv.name);
                for argc in 0..=3 {
                    for args in combos(argc, &pool(argc)) {
                        let vals = values(&args).into();
                        shard.call(&callable, &args, || {
                            builtin_method(&(recv.make)(), method, vals, &mut first_arg)
                        });
                    }
                }
                let keyword = CallArgs::keyed(Vec::new(), vec![(UNKNOWN_METHOD, Value::None)]);
                shard.call(&callable, &[UNKNOWN_KEYWORD], || {
                    builtin_method(&(recv.make)(), method, keyword, &mut first_arg)
                });
            }
        }
    }
    for recv in wide() {
        let callable = format!("{}.{UNKNOWN_METHOD}", recv.name);
        shard.call(&callable, &[], || {
            builtin_method(
                &(recv.make)(),
                UNKNOWN_METHOD,
                Vec::new().into(),
                &mut first_arg,
            )
        });
    }
}

fn snapshot_path(shard: &str) -> PathBuf {
    path(&format!("{SNAPSHOT_DIR}/{shard}.txt"))
}

fn difference(shard: &str, expected: &str, actual: &str) -> String {
    let old: Vec<&str> = expected.lines().collect();
    let new: Vec<&str> = actual.lines().collect();
    let first = old
        .iter()
        .zip(&new)
        .position(|(a, b)| a != b)
        .unwrap_or(old.len().min(new.len()));
    let old_set: BTreeSet<&str> = old.iter().copied().collect();
    let new_set: BTreeSet<&str> = new.iter().copied().collect();
    let gone: Vec<String> = old
        .iter()
        .filter(|line| !new_set.contains(*line))
        .take(SHOWN_LINES)
        .map(|line| format!("  - {line}"))
        .collect();
    let added: Vec<String> = new
        .iter()
        .filter(|line| !old_set.contains(*line))
        .take(SHOWN_LINES)
        .map(|line| format!("  + {line}"))
        .collect();
    format!(
        "{SNAPSHOT_DIR}/{shard}.txt first differs at line {}:\n{}\n{}",
        first + 1,
        gone.join("\n"),
        added.join("\n")
    )
}

/// Removed on drop, so a fill that panics leaves nothing behind either.
struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Sandbox {
        let dir = std::env::temp_dir().join(format!("doge-guards-messages-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create the sandbox");
        Sandbox(dir)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The only test in this binary: it changes the working directory, so `fetch` writes land in a
/// fresh sandbox and no other test can observe the move.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "file-system outcomes differ per OS; the snapshot is recorded on Linux"
)]
fn runtime_messages_match_the_snapshot() {
    let sandbox = Sandbox::new();
    std::env::set_current_dir(&sandbox.0).expect("enter the sandbox");
    let areas: [(&str, Fill); 4] = [
        ("operators", operators),
        ("builtins", builtins),
        ("stdlib", stdlib),
        ("methods", methods),
    ];
    let mut shards = Vec::new();
    for (name, fill) in areas {
        let mut shard = Shard::default();
        fill(&mut shard);
        shards.push((name, shard));
    }
    std::env::set_current_dir(path("")).expect("leave the sandbox");
    drop(sandbox);

    let panics: Vec<String> = shards
        .iter()
        .flat_map(|(_, shard)| shard.panics.iter().cloned())
        .collect();
    assert!(
        panics.is_empty(),
        "These calls panic; the runtime must return a catchable DogeError instead (root rules 2 \
         and 11):\n  {}",
        panics.join("\n  ")
    );

    if std::env::var_os(BLESS_VAR).is_some() {
        fs::create_dir_all(path(SNAPSHOT_DIR)).expect("create the snapshot directory");
        for (name, shard) in &shards {
            fs::write(snapshot_path(name), shard.text()).expect("write a snapshot");
        }
        return;
    }
    let problems: Vec<String> = shards
        .iter()
        .filter_map(|(name, shard)| {
            let actual = shard.text();
            match read(&snapshot_path(name)) {
                Ok(expected) if expected == actual => None,
                Ok(expected) => Some(difference(name, &expected, &actual)),
                Err(_) => Some(format!("{SNAPSHOT_DIR}/{name}.txt is missing")),
            }
        })
        .collect();
    assert!(
        problems.is_empty(),
        "A runtime error message changed.\n\n{}\n\nIf the change is deliberate, re-bless the \
         snapshot and commit it with the change:\n  {BLESS}",
        problems.join("\n\n")
    );
}

/// The caret under `line` from `col` to `end_col` as a compile diagnostic draws it
/// and as an uncaught runtime error's report does: what follows the gutter.
fn carets(line: &str, col: u32, end_col: u32) -> (String, String) {
    let span = doge_compiler::Span {
        start: 0,
        end: 0,
        line: 1,
        col,
        end_line: 1,
        end_col,
    };
    let diagnostic = doge_compiler::Diagnostic::new(
        doge_compiler::codes::UNKNOWN_CHARACTER,
        "t.doge",
        span,
        line,
        "m",
    )
    .render();
    let sources: &[(&str, &[&str])] = &[("t.doge", &[line])];
    let err = DogeError::type_error("m").at(doge_runtime::site(0, 1, col, 1, end_col, ""));
    let report = doge_runtime::uncaught_report(&err, sources, false);
    let caret = |text: &str| {
        text.lines()
            .find(|row| row.contains('^'))
            .and_then(|row| row.split_once("| "))
            .map(|(_, marks)| marks.to_string())
            .unwrap_or_default()
    };
    (caret(&diagnostic), caret(&report))
}

/// An uncaught runtime error is drawn like a compile diagnostic: the caret lines
/// up the same way under tabs, emoji, and CJK text. The runtime cannot depend on
/// the compiler, so each crate measures the underline itself, and this keeps them
/// equal. (Colour has one rule, `doge_runtime::use_color`: guard `one_colour_rule`.)
#[test]
fn runtime_report_matches_diagnostics() {
    for (line, col, end_col) in [
        ("bark \"🐶🐶\" + nope", 13, 17),
        ("\tbark x", 7, 8),
        ("bark \"犬\" + x", 11, 12),
        ("wow", 4, 4),
        ("such x = 1", 6, 6),
    ] {
        let (diagnostic, report) = carets(line, col, end_col);
        assert_eq!(report, diagnostic, "caret under {line:?} from column {col}");
    }
}
