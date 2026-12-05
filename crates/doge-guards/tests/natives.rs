use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Once;

use doge_compiler::{Expr, Param, Params, Slot, Span, BUILTINS, MODULES, PACK_ZOOM_RUNTIME_FN};
use doge_guards::contract::fail_unless;
use doge_runtime::natives::{engine_native, module_const, native};
use doge_runtime::{CallArgs, DogeError, DogeResult, Engine, Signature, Value};

const MISCOUNTED: &str = "compiler bug: the native ";

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// An engine with no program behind it, for calling the natives that take one.
struct NoProgram;

impl Engine for NoProgram {
    fn call(&mut self, _: Value, _: Vec<Value>) -> DogeResult<Value> {
        Err(DogeError::type_error("no function runs in this guard"))
    }

    fn inherits(&self, _: u32, _: u32) -> bool {
        false
    }

    fn has_method(&self, _: u32, _: &str) -> bool {
        false
    }
}

type Wrapper = Box<dyn Fn(&[Value]) -> DogeResult<Value>>;

/// The native wired to `runtime_fn`, an engine native given [`NoProgram`].
fn wrapper(runtime_fn: &str) -> Option<Wrapper> {
    match (native(runtime_fn), engine_native(runtime_fn)) {
        (Some(plain), _) => Some(Box::new(plain)),
        (None, Some(engine)) => Some(Box::new(move |args| engine(args, &mut NoProgram))),
        (None, None) => None,
    }
}

/// The panic message of `wrapper(args)`, if it panics. Only this thread's
/// expected panics are silenced; the other tests keep the default report.
fn panic_message(wrapper: &Wrapper, args: &[Value]) -> Option<String> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let default = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !QUIET.with(Cell::get) {
                default(info);
            }
        }));
    });
    QUIET.with(|quiet| quiet.set(true));
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| wrapper(args)));
    QUIET.with(|quiet| quiet.set(false));
    let payload = outcome.err()?;
    let message = payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default();
    Some(message)
}

/// Every builtin and stdlib function in the compiler tables, as
/// `(name, runtime_fn, min, max)`.
fn table_natives() -> Vec<(String, &'static str, usize, usize)> {
    let builtins = BUILTINS.iter().map(|builtin| {
        let (min, max) = builtin.arity_range();
        (builtin.name.to_string(), builtin.runtime_fn, min, max)
    });
    let members = MODULES.iter().flat_map(|module| {
        module.funcs.iter().map(move |func| {
            let (min, max) = func.arity_range();
            let name = format!("{}.{}", module.name, func.name);
            (name, func.runtime_fn, min, max)
        })
    });
    builtins.chain(members).collect()
}

#[test]
fn every_table_function_has_a_native() {
    let problems: Vec<String> = table_natives()
        .into_iter()
        .filter(|(_, runtime_fn, _, _)| *runtime_fn != PACK_ZOOM_RUNTIME_FN)
        .filter(|(_, runtime_fn, _, _)| wrapper(runtime_fn).is_none())
        .map(|(name, runtime_fn, _, _)| format!("{name}: no native for `{runtime_fn}`"))
        .collect();
    fail_unless(
        problems,
        "Every BUILTINS/MODULES entry needs a wrapper in the `natives!` list of \
         crates/doge-runtime/src/natives.rs, named by its runtime_fn.",
    );
}

#[test]
fn every_module_constant_has_a_value() {
    let problems: Vec<String> = MODULES
        .iter()
        .flat_map(|module| module.consts.iter().map(move |c| (module.name, c)))
        .filter(|(_, (_, runtime_fn))| module_const(runtime_fn).is_none())
        .map(|(module, (name, runtime_fn))| format!("{module}.{name}: no const `{runtime_fn}`"))
        .collect();
    fail_unless(
        problems,
        "Every MODULES constant names a runtime fn listed under `consts` in the `natives!` \
         list of crates/doge-runtime/src/natives.rs.",
    );
}

/// `none` arguments make each in-range call a quick type error (or a harmless
/// result), so no native sleeps, touches files, or opens sockets here; the
/// ones that would read stdin, write stderr, or end the process are skipped.
/// An out-of-range count is a `compiler bug:` panic. A native taking any
/// number of arguments is tried up to two past its minimum.
#[test]
fn every_native_accepts_exactly_its_table_range() {
    let mut problems = Vec::new();
    for (name, runtime_fn, min, max) in table_natives() {
        let Some(wrapper) = wrapper(runtime_fn) else {
            continue;
        };
        let widest = max.saturating_add(1).min(min + 3);
        for argc in 0..=widest {
            let leaves_the_process = match runtime_fn {
                "gib" | "env_slurp" => argc == 0,
                "env_exit" => argc <= 1,
                "env_whine" => argc == 1,
                _ => false,
            };
            if leaves_the_process {
                continue;
            }
            let panicked = panic_message(&wrapper, &vec![Value::None; argc]);
            let miscounted = panicked
                .as_deref()
                .is_some_and(|message| message.starts_with(MISCOUNTED));
            if let Some(message) = panicked.filter(|_| !miscounted) {
                problems.push(format!(
                    "{name}: `{runtime_fn}` panics on {argc} `none` arguments: {message}"
                ));
                continue;
            }
            let in_range = (min..=max).contains(&argc);
            if miscounted == in_range {
                let verdict = if in_range { "rejects" } else { "accepts" };
                problems.push(format!(
                    "{name}: `{runtime_fn}` {verdict} {argc} arguments, table says {min}..={max}"
                ));
            }
        }
    }
    fail_unless(
        problems,
        "A native's wrapper in crates/doge-runtime/src/natives.rs must take exactly the \
         argument counts its BUILTINS/MODULES entry allows: one name per argument, after `;` \
         for an optional trailing one.",
    );
}

/// A runtime deprecation prints its code and headline, so both must match the
/// compiler's registry, which `doge explain` and the error index follow.
#[test]
fn every_runtime_deprecation_is_a_registered_warning() {
    let problems = doge_runtime::DEPRECATIONS
        .iter()
        .filter(|deprecation| {
            !doge_compiler::codes::ALL.iter().any(|code| {
                code.id == deprecation.code
                    && code.id.starts_with('W')
                    && code.headline == doge_runtime::DEPRECATED_HEADLINE
            })
        })
        .map(|deprecation| format!("  - {}", deprecation.code))
        .collect();
    fail_unless(
        problems,
        "Register each as a W code in crates/doge-compiler/src/diagnostics/codes.rs with the runtime's deprecation headline.",
    );
}

/// The built-in classes the compiler gives every program are the runtime's
/// error kinds, at the same class ids, and both keep the same `Error`
/// attributes read-only.
#[test]
fn builtin_classes_are_the_runtime_error_kinds() {
    let mut problems: Vec<String> = doge_compiler::BUILTIN_CLASSES
        .iter()
        .zip(doge_runtime::ErrorKind::ALL)
        .enumerate()
        .filter(|(id, (name, kind))| **name != kind.as_str() || kind.class_id() as usize != *id)
        .map(|(id, (name, kind))| format!("  - class {id}: {name} vs {}", kind.as_str()))
        .collect();
    if doge_compiler::BUILTIN_CLASSES.len() != doge_runtime::ErrorKind::ALL.len() {
        problems.push("  - the two lists differ in length".to_string());
    }
    if doge_compiler::ERROR_ATTRIBUTES != doge_runtime::ERROR_ATTRIBUTES {
        problems.push("  - the read-only Error attributes differ".to_string());
    }
    fail_unless(
        problems,
        "Keep BUILTIN_CLASSES and ERROR_ATTRIBUTES in crates/doge-compiler/src/symbols.rs in step with ErrorKind::ALL and ERROR_ATTRIBUTES in doge-runtime.",
    );
}

/// Each keyword list of up to two distinct names drawn from `pool`.
fn keyword_lists(pool: &[&'static str]) -> Vec<Vec<&'static str>> {
    let mut lists = vec![Vec::new()];
    for (at, first) in pool.iter().enumerate() {
        lists.push(vec![*first]);
        for second in pool.iter().filter(|name| *name != first).take(at + 1) {
            lists.push(vec![*first, *second]);
        }
    }
    lists
}

/// The runtime's binding of `positional` Ints (`0`, `1`, …) and keywords
/// valued `100`, `101`, …: per parameter its value, then what `rest` gathered,
/// or the error message.
fn runtime_binding(
    signature: &Signature,
    positional: usize,
    keywords: &[&'static str],
) -> Result<(Vec<Option<i64>>, Vec<i64>), String> {
    let int = |value: &Value| value.to_string().parse().unwrap_or(-1);
    let args = CallArgs::keyed(
        (0..positional).map(Value::int).collect(),
        (100..)
            .zip(keywords)
            .map(|(n, name)| (*name, Value::int(n)))
            .collect(),
    );
    let bound = signature.bind("f", args).map_err(|err| err.message)?;
    let slots = bound
        .slots
        .iter()
        .map(|slot| slot.as_ref().map(int))
        .collect();
    Ok((slots, bound.rest.iter().map(int).collect()))
}

/// Where the compiler's binding puts argument `index` (positionals, then
/// keywords), as [`runtime_binding`] values it.
fn written(index: usize, positional: usize) -> i64 {
    let index = index as i64;
    if index < positional as i64 {
        index
    } else {
        100 + index - positional as i64
    }
}

#[test]
fn run_time_binding_agrees_with_compile_time_binding() {
    let mut problems = Vec::new();
    let user: [(&[&'static str], usize, Option<&'static str>); 5] = [
        (&["a"], 1, None),
        (&["a", "b"], 1, None),
        (&[], 0, Some("rest")),
        (&["a", "b"], 1, Some("rest")),
        (&["a", "b", "c"], 1, None),
    ];
    for (names, required, rest) in user {
        let params = Params {
            params: names
                .iter()
                .enumerate()
                .map(|(at, name)| Param {
                    name: name.to_string(),
                    default: (at >= required).then_some(Expr::None {
                        span: Span::default(),
                    }),
                    span: Span::default(),
                })
                .collect(),
            vararg: rest.map(str::to_string),
        };
        let signature = Signature::named(names, required, rest);
        for keywords in keyword_lists(&["a", "b", "c", "rest", "zz"]) {
            for positional in 0..=4 {
                let compiled = match params.bind_plan(positional, &keywords) {
                    Ok(plan) => Ok((
                        plan.slots
                            .iter()
                            .map(|slot| match slot {
                                Slot::Arg(i) => Some(written(*i, positional)),
                                Slot::Kw(j) => Some(100 + *j as i64),
                                Slot::Default(_) => None,
                            })
                            .collect(),
                        plan.rest.into_iter().flatten().map(|i| i as i64).collect(),
                    )),
                    Err(err) => Err(err.message("f", &params)),
                };
                let ran = runtime_binding(&signature, positional, &keywords);
                if compiled != ran {
                    problems.push(format!(
                        "f{names:?} rest {rest:?} with {positional} and {keywords:?}: compiler {compiled:?}, runtime {ran:?}"
                    ));
                }
            }
        }
    }
    let natives = BUILTINS.iter().map(|b| b.signature()).chain(
        MODULES
            .iter()
            .flat_map(|module| module.funcs.iter().map(|func| func.signature())),
    );
    for table in natives {
        let signature = Signature {
            names: table.names,
            required: table.required,
            positional_only: table.positional_only,
            rest: table.rest,
            shape: table.hint,
        };
        let mut pool: Vec<&'static str> = table.names.to_vec();
        pool.extend(table.rest);
        pool.push("zz");
        for keywords in keyword_lists(&pool) {
            for positional in 0..=table.names.len() + 1 {
                let compiled = match table.bind(positional, &keywords) {
                    Ok(slots) => {
                        let named = table.names.len();
                        let value = |slot: &Option<usize>| slot.map(|i| written(i, positional));
                        Ok((
                            slots.iter().take(named).map(value).collect(),
                            slots
                                .iter()
                                .skip(named)
                                .flatten()
                                .map(|i| *i as i64)
                                .collect(),
                        ))
                    }
                    Err(err) => Err(err.describe("f", || {
                        doge_compiler::arity_phrase(table.required, table.max())
                    })),
                };
                let ran = runtime_binding(&signature, positional, &keywords);
                if compiled != ran {
                    problems.push(format!(
                        "native {:?} with {positional} and {keywords:?}: compiler {compiled:?}, runtime {ran:?}",
                        table.names
                    ));
                }
            }
        }
    }
    fail_unless(
        problems,
        "a call through a value binds as a direct call does: crates/doge-runtime/src/bind.rs \
         `Signature::bind` against the compiler's `Params::bind_plan` and `NativeSignature::bind`",
    );
}
