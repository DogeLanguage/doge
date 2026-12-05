//! Arity errors read the same in the checker and the runtime, in the owner's wording.

use doge_guards::contract::fail_unless;

/// The arity wording the owner chose: `2 arguments`, `1 or 2 arguments`, `1 to 3 arguments`.
fn owner_arity(min: usize, max: usize) -> String {
    match max - min {
        0 if min == 1 => "1 argument".to_string(),
        0 => format!("{min} arguments"),
        1 => format!("{min} or {max} arguments"),
        _ => format!("{min} to {max} arguments"),
    }
}

/// The first compile error `source` gets, if any.
pub(super) fn compile_error(source: &str) -> Option<String> {
    let diags = doge_compiler::load("parity.doge", source).map_or_else(
        |diags| diags,
        |program| doge_compiler::check_program(&program),
    );
    let error =
        |diag: &&doge_compiler::Diagnostic| diag.severity() == doge_compiler::Severity::Error;
    diags.iter().find(error).map(|diag| diag.message.clone())
}

fn args(count: usize) -> String {
    vec!["1"; count].join(", ")
}

#[test]
fn arity_wording_parity() {
    let mut problems = Vec::new();
    for (min, max) in [
        (0usize, 0usize),
        (1, 1),
        (2, 2),
        (0, 1),
        (1, 2),
        (1, 3),
        (0, 2),
    ] {
        let mut params: Vec<String> = (0..min).map(|i| format!("p{i}")).collect();
        params.extend((min..max).map(|i| format!("p{i} = 0")));
        let header = if params.is_empty() {
            "such f:".to_string()
        } else {
            format!("such f much {}:", params.join(", "))
        };
        for got in [min.checked_sub(1), Some(max + 1)].into_iter().flatten() {
            let expected = format!("f takes {}, got {got}", owner_arity(min, max));
            let source = format!("{header}\n    return 0\nwow\nf({})\nwow\n", args(got));
            let compiled = compile_error(&source).unwrap_or_default();
            let runtime = doge_runtime::function_arity_error("f", min, Some(max), got).message;
            for (engine, said) in [("compiler", compiled), ("runtime", runtime)] {
                if said != expected {
                    problems.push(format!("{engine}: {said:?}, expected {expected:?}"));
                }
            }
        }
    }
    for min in 0..=3usize {
        for max in [None, Some(min), Some(min + 1), Some(min + 2)] {
            for got in 0..=5 {
                let compiler = format!(
                    "f takes {}, got {got}",
                    doge_compiler::arity_phrase(min, max)
                );
                let runtime = doge_runtime::function_arity_error("f", min, max, got).message;
                if compiler != runtime {
                    problems.push(format!("compiler {compiler:?} != runtime {runtime:?}"));
                }
            }
        }
    }
    for min in 1..=2usize {
        let required: Vec<String> = (0..min).map(|i| format!("p{i}")).collect();
        let source = format!(
            "such f much {}, many rest:\n    return 0\nwow\nf({})\nwow\n",
            required.join(", "),
            args(min - 1)
        );
        let noun = if min == 1 { "argument" } else { "arguments" };
        let expected = format!("f takes at least {min} {noun}, got {}", min - 1);
        let said = compile_error(&source).unwrap_or_default();
        if said != expected {
            problems.push(format!("compiler: {said:?}, expected {expected:?}"));
        }
    }
    let bounded = doge_compiler::BUILTINS
        .iter()
        .filter(|builtin| builtin.shape != doge_compiler::BuiltinShape::Variadic);
    for builtin in bounded {
        let (min, max) = builtin.arity_range();
        let source = format!("{}({})\nwow\n", builtin.name, args(max + 1));
        let expected = format!(
            "{} takes {}, got {}",
            builtin.name,
            owner_arity(min, max),
            max + 1
        );
        let said = compile_error(&source).unwrap_or_default();
        if said != expected {
            problems.push(format!("compiler: {said:?}, expected {expected:?}"));
        }
    }
    for module in doge_compiler::MODULES {
        for func in module.funcs {
            let (min, max) = func.arity_range();
            let call = format!("{}.{}", module.name, func.name);
            let source = format!("so {}\n{call}({})\nwow\n", module.name, args(max + 1));
            let expected = format!("{call} takes {}, got {}", owner_arity(min, max), max + 1);
            let said = compile_error(&source).unwrap_or_default();
            if said != expected {
                problems.push(format!("compiler: {said:?}, expected {expected:?}"));
            }
        }
    }
    fail_unless(
        problems,
        "Arity errors read the same in the checker and the runtime: `takes 2 arguments` when \
         exact, `takes 1 or 2 arguments` when one is optional, `takes 1 to 3 arguments` for a \
         wider range, `takes at least 1 argument` for a variadic. Word them through \
         `doge_compiler::arity_phrase` and the runtime's `arity_phrase`, kept equal.",
    );
}

#[test]
fn missing_parameter_wording_parity() {
    let source = "such k much a, b, c = 0:\n    return a\nwow\nk(c = 1, b = 2)\nwow\n";
    let compiled = compile_error(source).unwrap_or_default();
    let signature = doge_runtime::Signature::named(&["a", "b", "c"], 2, None);
    let keywords = vec![
        ("c", doge_runtime::Value::None),
        ("b", doge_runtime::Value::None),
    ];
    let runtime = signature
        .bind("k", doge_runtime::CallArgs::keyed(Vec::new(), keywords))
        .err()
        .map(|err| err.message)
        .unwrap_or_default();
    let expected = "k is missing parameter a";
    let problems: Vec<String> = [("compiler", compiled), ("runtime", runtime)]
        .into_iter()
        .filter(|(_, said)| said != expected)
        .map(|(engine, said)| format!("{engine}: {said:?}, expected {expected:?}"))
        .collect();
    fail_unless(
        problems,
        "A keyword call that passes enough arguments but leaves a required parameter unfilled \
         reads `k is missing parameter a` in the checker and the runtime alike.",
    );
}
