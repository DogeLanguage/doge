use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Once;

use doge_compiler::{BUILTINS, MODULES, PACK_ZOOM_RUNTIME_FN};
use doge_guards::contract::fail_unless;
use doge_runtime::natives::{module_const, native, NativeFn};
use doge_runtime::Value;

const MISCOUNTED: &str = "compiler bug: the native ";

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// The panic message of `wrapper(args)`, if it panics. Only this thread's
/// expected panics are silenced; the other tests keep the default report.
fn panic_message(wrapper: NativeFn, args: &[Value]) -> Option<String> {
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
        .filter(|(_, runtime_fn, _, _)| native(runtime_fn).is_none())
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
/// result), so no native sleeps, touches files, or opens sockets here. An
/// out-of-range count is a `compiler bug:` panic.
#[test]
fn every_native_accepts_exactly_its_table_range() {
    let mut problems = Vec::new();
    for (name, runtime_fn, min, max) in table_natives() {
        let Some(wrapper) = native(runtime_fn) else {
            continue;
        };
        for argc in 0..=max + 1 {
            let reads_stdin = runtime_fn == "gib" && argc == 0;
            if reads_stdin {
                continue;
            }
            let panicked = panic_message(wrapper, &vec![Value::None; argc]);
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
