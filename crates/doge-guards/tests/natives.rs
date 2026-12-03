use doge_compiler::{BUILTINS, MODULES, PACK_ZOOM_RUNTIME_FN};
use doge_guards::contract::fail_unless;
use doge_runtime::natives::{module_const, native};
use doge_runtime::Value;

const MISCOUNTED: &str = "doge bug:";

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
/// result), so no native sleeps, touches files, or opens sockets here.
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
            let miscounted = match wrapper(&vec![Value::None; argc]) {
                Ok(_) => false,
                Err(err) => err.message.starts_with(MISCOUNTED),
            };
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
