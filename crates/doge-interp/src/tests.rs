//! Asserts on returned values and raised errors; the examples suite covers stdout.

use super::*;
use doge_runtime::ErrorKind;

/// Every test runs on the big stack the CLI uses; `Rc` state never leaves the thread.
fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(doge_runtime::BIG_STACK_BYTES)
        .spawn(f)
        .expect("spawns")
        .join()
        .expect("joins")
}

/// A snippet as the REPL hands it over, its modules loaded from the working directory.
fn snippet(path: &str, source: &str, script: dc::Script) -> Snippet {
    let modules = dc::load_snippet_modules(
        std::path::Path::new("."),
        path,
        source,
        &script,
        dc::DependencyMap::new(),
    )
    .expect("the snippet's modules load");
    Snippet {
        path: path.to_string(),
        source: source.to_string(),
        script,
        modules,
    }
}

/// The display form of the snippet's trailing expression.
fn eval(source: &str) -> String {
    let source = source.to_string();
    on_big_stack(move || {
        let mut interp = Interp::new();
        let script = match dc::parse_repl("test.doge", &source) {
            dc::ReplParse::Complete(script) => script,
            _ => panic!("snippet did not parse: {source:?}"),
        };
        dc::check_snippet("test.doge", &source, &script, &SessionScope::empty())
            .into_result()
            .expect("checks");
        interp
            .eval_snippet(snippet("test.doge", &source, script))
            .expect("runs cleanly")
            .expect("has a trailing expression")
            .to_string()
    })
}

fn run_err(source: &str) -> ErrorKind {
    let source = source.to_string();
    on_big_stack(move || {
        let program = dc::load_program("test.doge", &source).expect("parses and loads");
        dc::check_program(&program).into_result().expect("checks");
        Interp::new()
            .run(std::sync::Arc::new(program))
            .expect_err("expected a runtime error")
            .kind
    })
}

#[test]
fn arithmetic_and_precedence() {
    assert_eq!(eval("2 + 3 * 4\n"), "14");
    assert_eq!(eval("7 / 2\n"), "3.5");
    assert_eq!(eval("7 // 2\n"), "3");
    assert_eq!(eval("2 ** 10\n"), "1024");
}

#[test]
fn every_float_reads_back_from_the_literal_bark_prints() {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut bits = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let edges = [0.0, -0.0, 1e-4, 1e16, f64::MAX, f64::MIN_POSITIVE, 5e-324];
    let random = (0..5_000).map(|_| f64::from_bits(bits()));
    let shown: Vec<String> = edges
        .into_iter()
        .chain(random)
        .filter(|x| x.is_finite())
        .map(|x| Value::Float(x).to_string())
        .collect();
    let list = format!("[{}]", shown.join(", "));
    assert_eq!(eval(&format!("{list}\n")), list);
}

#[test]
fn strings_and_collections() {
    assert_eq!(eval("\"much \" + \"wow\"\n"), "much wow");
    assert_eq!(eval("len([1, 2, 3])\n"), "3");
    assert_eq!(eval("[1, 2, 3][-1]\n"), "3");
    assert_eq!(eval("{\"a\": 1}[\"a\"]\n"), "1");
}

#[test]
fn short_circuit_and_or_yield_bools() {
    assert_eq!(eval("true and false\n"), "false");
    assert_eq!(eval("false or 5\n"), "true");
    assert_eq!(eval("1 and 0\n"), "false");
}

#[test]
fn closures_capture_and_share_state() {
    let source = "\
such make:
    such n = 0
    such step:
        very n = n + 1
        return n
    wow
    return step
wow
such c = make()
c()
c()
c()
";
    assert_eq!(eval(source), "3");
}

#[test]
fn recursion_computes_and_is_bounded() {
    let fib = "\
such fib much n:
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)
wow
fib(10)
";
    assert_eq!(eval(fib), "55");

    let runaway = "\
such loop much n:
    return loop(n + 1)
wow
loop(0)
wow
";
    assert_eq!(run_err(runaway), ErrorKind::RecursionLimit);
}

#[test]
fn objects_inheritance_and_super() {
    let source = "\
many Animal:
    such init much name:
        self.name = name
    wow
    such speak:
        return self.name + \" makes a sound\"
    wow
wow
many Dog much Animal:
    such speak:
        return super.speak() + \" (woof)\"
    wow
wow
such d = Dog(\"kabosu\")
d.speak()
";
    assert_eq!(eval(source), "kabosu makes a sound (woof)");
}

#[test]
fn class_name_is_a_first_class_value() {
    let source = "\
many Shibe:
    such speak:
        return \"bork\"
    wow
wow
such f = Shibe
f
";
    assert_eq!(eval(source), "<class Shibe>");
}

#[test]
fn class_values_compare_by_identity() {
    let source = "\
many Shibe:
    such go:
        return 1
    wow
wow
many Corgi:
    such go:
        return 1
    wow
wow
[Shibe == Shibe, Shibe == Corgi]
";
    assert_eq!(eval(source), "[true, false]");
}

#[test]
fn a_class_value_in_a_collection_constructs_an_instance() {
    let source = "\
many Shibe:
    such init much name:
        self.name = name
    wow
wow
such factories = [Shibe]
such pet = factories[0](\"kabosu\")
pet.name
";
    assert_eq!(eval(source), "kabosu");
}

#[test]
fn a_class_value_with_no_init_constructs_from_no_arguments() {
    let source = "\
many Empty:
    such tag:
        return \"t\"
    wow
wow
such make = Empty
make().tag()
";
    assert_eq!(eval(source), "t");
}

#[test]
fn calling_a_class_value_with_wrong_arity_is_catchable() {
    let source = "\
many Shibe:
    such init much name:
        self.name = name
    wow
wow
such f = Shibe
such kind = none
pls
    f()
oh no err!
    kind = err.type
kind
";
    assert_eq!(eval(source), "TypeError");
}

#[test]
fn method_read_as_a_value_is_a_bound_method() {
    let source = "\
many Shibe:
    such init much name:
        self.name = name
    wow
    such speak:
        return self.name + \" says bork\"
    wow
wow
such a = Shibe(\"kabosu\")
such say = a.speak
[say(), a.speak]
";
    assert_eq!(eval(source), "[\"kabosu says bork\", <method Shibe.speak>]");
}

#[test]
fn bound_collection_method_mutates_its_receiver() {
    let source = "\
such xs = [1, 2]
such push = xs.append
push(3)
xs
";
    assert_eq!(eval(source), "[1, 2, 3]");
}

#[test]
fn sort_calls_its_key_through_the_interpreter() {
    let source = "\
such second much p:
    return p[1]
wow
such ps = [[\"a\", 2], [\"b\", 1], [\"c\", 2]]
such sort_ps = ps.sort
sort_ps(second)
ps
";
    assert_eq!(eval(source), "[[\"b\", 1], [\"a\", 2], [\"c\", 2]]");
}

#[test]
fn a_sort_key_error_propagates_from_the_key_function() {
    let source = "\
such boom much x:
    bonk \"no\"
wow
such xs = [2, 1]
xs.sort(boom)
wow
";
    assert_eq!(run_err(source), ErrorKind::Bonk);
}

#[test]
fn bound_methods_compare_by_receiver_and_name() {
    let source = "\
many Shibe:
    such speak:
        return 1
    wow
wow
such a = Shibe()
such b = Shibe()
[a.speak == a.speak, a.speak == b.speak]
";
    assert_eq!(eval(source), "[true, false]");
}

#[test]
fn a_field_shadows_a_method_of_the_same_name() {
    let source = "\
many Shibe:
    such speak:
        return 1
    wow
wow
such a = Shibe()
a.speak = \"field\"
a.speak
";
    assert_eq!(eval(source), "field");
}

#[test]
fn reading_a_missing_name_off_an_object_is_catchable() {
    let source = "\
many Shibe:
    such speak:
        return 1
    wow
wow
such a = Shibe()
a.fly
wow
";
    assert_eq!(run_err(source), ErrorKind::AttrError);
}

#[test]
fn try_catch_binds_a_structured_error() {
    let source = "\
such kind = none
pls
    such xs = [1]
    such missing = xs[5]
oh no err!
    kind = err.type
kind
";
    assert_eq!(eval(source), "IndexOutOfBounds");
}

#[test]
fn destructuring_and_collectors() {
    assert_eq!(eval("such a, b = [1, 2]\nb\n"), "2");
    let source = "such first, many rest = [1, 2, 3, 4]\nrest\n";
    assert_eq!(eval(source), "[2, 3, 4]");
}

#[test]
fn uncaught_errors_carry_their_kind() {
    assert_eq!(run_err("bark 1 / 0\nwow\n"), ErrorKind::DivisionByZero);
    assert_eq!(run_err("bark [1][9]\nwow\n"), ErrorKind::IndexOutOfBounds);
    assert_eq!(run_err("bark 1 + \"x\"\nwow\n"), ErrorKind::TypeError);
    assert_eq!(run_err("amaze false\nwow\n"), ErrorKind::AssertError);
}

#[test]
fn defaults_and_varargs_bind_like_the_compiler() {
    assert_eq!(
        eval("such greet much name, mood = \"ok\":\n    return name + \" is \" + mood\nwow\ngreet(\"kabosu\")\n"),
        "kabosu is ok"
    );
    assert_eq!(
        eval("such tally much many xs:\n    return len(xs)\nwow\ntally(1, 2, 3)\n"),
        "3"
    );
}

#[test]
fn an_inherited_method_reports_arity_under_its_defining_class() {
    let source = "\
many A:
    such go much n, k = 2:
        return n + k
    wow
wow
many B much A:
    such hi:
        return 1
    wow
wow
such b = B()
such message = none
pls
    b.go(1, 2, 3)
oh no err!
    message = err.message
message
";
    assert_eq!(eval(source), "A.go takes 1 or 2 arguments, got 3");
}

#[test]
fn arguments_bind_before_the_call_counts_against_the_recursion_limit() {
    let source = "\
such two much a, b:
    return a + b
wow
such t = two
such dive much n:
    pls
        return dive(n + 1)
    oh no err!
        pls
            t(1)
        oh no inner!
            return inner.type
wow
dive(0)
";
    assert_eq!(eval(source), "TypeError");
}

#[test]
fn a_keyword_naming_the_variadic_reports_the_checker_detail() {
    let params = dc::Params {
        params: vec![dc::Param {
            name: "host".into(),
            default: None,
            span: dc::Span::default(),
        }],
        vararg: Some("guests".into()),
    };
    let err = on_big_stack(move || {
        let kwargs = vec![("guests".to_string(), Value::int(1))];
        Interp::new()
            .bind_args(&params, vec![Value::str("kabosu")], kwargs, "party")
            .expect_err("guests cannot be given by keyword")
            .message
    });
    assert_eq!(
        err,
        "guests is the many parameter and cannot be given by keyword"
    );
}

#[test]
fn stdlib_is_available() {
    assert_eq!(eval("so nerd\nnerd.sqrt(16.0)\n"), "4.0");
    assert_eq!(eval("so strings\nstrings.beeg(\"wow\")\n"), "WOW");
}

#[test]
fn run_then_call_entry_function_drives_tests_that_see_top_level_state() {
    let source = "so LABEL = \"kabosu\"\nsuch count = 41\ncount += 1\n\
                  such test_ok:\n    amaze LABEL == \"kabosu\" and count == 42\nwow\n\
                  such test_bad:\n    amaze false\nwow\nwow\n"
        .to_string();
    on_big_stack(move || {
        let program = dc::load_program("test.doge", &source).expect("parses and loads");
        dc::check_program(&program).into_result().expect("checks");
        let mut interp = Interp::new();
        interp
            .run(std::sync::Arc::new(program))
            .expect("the top-level code runs cleanly");
        assert!(
            interp.call_entry_function("test_ok").is_ok(),
            "the top-level constant and variable are set, so the test passes"
        );
        assert_eq!(
            interp
                .call_entry_function("test_bad")
                .expect_err("a failing amaze raises")
                .kind,
            ErrorKind::AssertError
        );
    });
}

/// Returns only the error kind, the `Send` part that can leave the big-stack thread.
fn run(source: &str) -> Result<(), ErrorKind> {
    let source = source.to_string();
    on_big_stack(move || {
        let program = dc::load_program("test.doge", &source).expect("parses and loads");
        dc::check_program(&program).into_result().expect("checks");
        Interp::new()
            .run(std::sync::Arc::new(program))
            .map_err(|err| err.kind)
    })
}

#[test]
fn pack_zoom_runs_a_pup_and_fetch_returns_its_result() {
    run("so pack\nsuch sq much n:\n    return n * n\nwow\nsuch p = pack.zoom(sq, [6])\namaze pack.fetch(p) == 36\nwow\n")
        .expect("the pup computes 36 and fetch returns it");
}

#[test]
fn a_pups_error_is_re_raised_by_fetch_in_the_interpreter() {
    run("so pack\nsuch boom much n:\n    bonk \"nope\"\nwow\nsuch p = pack.zoom(boom, [1])\npls\n    such r = pack.fetch(p)\noh no e!\n    amaze e.message == \"nope\"\n\nwow\n")
        .expect("the pup error is caught with its message intact");
}

#[test]
fn a_bowl_passes_a_value_between_pups_in_the_interpreter() {
    run("so pack\nsuch feed much b:\n    pack.drop(b, 7)\n    return 0\nwow\nsuch b = pack.bowl()\nsuch p = pack.zoom(feed, [b])\namaze pack.sniff(b) == 7\nsuch done = pack.fetch(p)\nwow\n")
        .expect("a value dropped in a pup is sniffed on the main thread");
}

fn check_after(earlier: &'static [&'static str], next: &'static str) -> Result<(), String> {
    on_big_stack(move || {
        let mut interp = Interp::new();
        for source in earlier {
            let dc::ReplParse::Complete(script) = dc::parse_repl("repl.doge", source) else {
                panic!("snippet did not parse: {source:?}");
            };
            dc::check_snippet("repl.doge", source, &script, &interp.session_scope())
                .into_result()
                .expect("earlier snippet checks");
            interp
                .eval_snippet(snippet("repl.doge", source, script))
                .expect("runs");
        }
        let dc::ReplParse::Complete(script) = dc::parse_repl("repl.doge", next) else {
            panic!("snippet did not parse: {next:?}");
        };
        dc::check_snippet("repl.doge", next, &script, &interp.session_scope())
            .into_result()
            .map(drop)
            .map_err(|diags| diags[0].message.clone())
    })
}

#[test]
fn a_repl_keyword_on_a_method_binds_when_it_runs() {
    assert!(check_after(&["such xs = [1]\n"], "xs.sort(reverse = true)\n").is_ok());
}

const DEFINE_F: &str = "such f much a:\n    return a\nwow\n";

#[test]
fn a_repl_call_is_checked_against_earlier_snippets() {
    let err = check_after(&[DEFINE_F], "f(1, 2)\n").unwrap_err();
    assert_eq!(err, "f takes 1 argument, got 2");
    let class =
        &["many Shibe:\n    such init much name:\n        self.name = name\n    wow\nwow\n"];
    let err = check_after(class, "Shibe()\n").unwrap_err();
    assert_eq!(err, "Shibe takes 1 argument, got 0");
    let err = check_after(&["so nerd\n"], "nerd.sqrt(1, 2)\n").unwrap_err();
    assert_eq!(err, "nerd.sqrt takes 1 argument, got 2");
}

#[test]
fn a_rebound_repl_function_is_no_longer_arity_checked() {
    assert!(check_after(&[DEFINE_F, "such f = len\n"], "f(1, 2)\n").is_ok());
}

#[test]
fn a_keyword_naming_a_required_method_parameter_is_a_catchable_type_error() {
    let (kind, message) = on_big_stack(|| {
        let source = "such xs = [1]\nxs.append(item = 1)\nwow\n";
        let program = dc::load_program("test.doge", source).expect("parses and loads");
        let err = Interp::new()
            .run(std::sync::Arc::new(program))
            .expect_err("a required method parameter is positional");
        (err.kind, err.message)
    });
    assert_eq!(kind, ErrorKind::TypeError);
    assert_eq!(
        message,
        "List.append takes item by position, not by keyword"
    );
}

#[test]
fn a_keyword_on_a_bound_method_value_binds_by_name() {
    let message = on_big_stack(|| {
        let mut interp = Interp::new();
        let dc::ReplParse::Complete(script) =
            dc::parse_repl("test.doge", "such xs = [1]\nxs.append\n")
        else {
            panic!("snippet did not parse");
        };
        let method = interp
            .eval_snippet(snippet("test.doge", "such xs = [1]\nxs.append\n", script))
            .expect("runs")
            .expect("echoes the bound method");
        let kwargs = vec![("x".to_string(), Value::int(1))];
        interp
            .call_value(method, Vec::new(), kwargs)
            .expect_err("List.append has no parameter x")
            .message
    });
    assert_eq!(message, "List.append has no parameter x");
}

#[test]
fn pack_zoom_through_a_value_checks_the_table_arity() {
    run("so pack\nsuch sq much n:\n    return n * n\nwow\nsuch zoom = pack.zoom\npls\n    zoom(sq)\noh no e!\n    amaze e.message == \"pack.zoom takes 2 arguments, got 1\"\n\namaze pack.fetch(zoom(sq, [3])) == 9\nwow\n")
        .expect("a short call is a catchable arity error and a full one runs");
}

#[test]
fn a_nested_function_runs_its_own_definition() {
    let source = "\
such helper:
    return \"top\"
wow
many Shibe:
    such helper:
        return \"method\"
    wow
wow
such f:
    such helper:
        return \"in f\"
    wow
    return helper()
wow
such g:
    if true:
        such helper:
            return \"in g\"
        wow
    return helper()
wow
[f(), g(), helper()]
";
    assert_eq!(eval(source), "[\"in f\", \"in g\", \"top\"]");
}

#[test]
fn a_nested_function_named_like_a_method_using_super_runs_itself() {
    let source = "\
many Dog:
    such speak:
        return \"woof\"
    wow
wow
many Shibe much Dog:
    such speak:
        return super.speak() + \"!\"
    wow
wow
such talk:
    such speak:
        return \"nested\"
    wow
    return speak()
wow
[talk(), Shibe().speak()]
";
    assert_eq!(eval(source), "[\"nested\", \"woof!\"]");
}

fn session(snippets: &'static [&'static str]) -> String {
    on_big_stack(move || {
        let mut interp = Interp::new();
        let mut echo = None;
        for source in snippets {
            let dc::ReplParse::Complete(script) = dc::parse_repl("repl.doge", source) else {
                panic!("snippet did not parse: {source:?}");
            };
            dc::check_snippet("repl.doge", source, &script, &interp.session_scope())
                .into_result()
                .expect("snippet checks");
            echo = interp
                .eval_snippet(snippet("repl.doge", source, script))
                .expect("runs");
        }
        echo.expect("the last snippet echoes").to_string()
    })
}

const DOG: &str = "many Dog:\n    such speak:\n        return \"woof\"\n    wow\nwow\n";
const SHIBE: &str =
    "many Shibe much Dog:\n    such speak:\n        return super.speak() + \"!\"\n    wow\nwow\n";

#[test]
fn repl_super_resolves_against_the_parent_the_class_was_defined_with() {
    const NEW_DOG: &str = "many Dog:\n    such sit:\n        return 1\n    wow\nwow\n";
    assert_eq!(session(&[DOG, SHIBE, "Shibe().speak()\n"]), "woof!");
    assert_eq!(
        session(&[DOG, SHIBE, NEW_DOG, "Shibe().speak()\n"]),
        "woof!"
    );
}

#[test]
fn repl_super_needs_a_parent_class_still_in_scope() {
    let err = check_after(&[DOG, "such Dog = 1\n"], SHIBE).unwrap_err();
    assert_eq!(err, "Shibe inherits from Dog, which is not a class here");
}

thread_local! {
    static PROBED_AT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Stands in for `len`: records where on the stack the interpreter called it.
fn stack_probe(_: &[Value]) -> doge_runtime::DogeResult<Value> {
    let marker = 0u8;
    let at = std::ptr::from_ref(std::hint::black_box(&marker)) as usize;
    PROBED_AT.with(|probed| probed.set(at));
    Ok(Value::int(0))
}

/// A program nested the given number of levels deep, calling `len` at the bottom.
type Nest = fn(usize) -> String;

/// The stack one more level of `nest` costs the interpreter, in bytes: where
/// `len` runs `SHALLOW` levels deep against `DEEP` levels deep, on one thread.
fn stack_per_level(nest: Nest) -> usize {
    const SHALLOW: usize = 10;
    const DEEP: usize = 150;
    let probe_at = move |depth: usize| {
        let source = nest(depth);
        let program = dc::load_program("probe.doge", &source).expect("parses and loads");
        dc::check_program(&program).into_result().expect("checks");
        let mut interp = Interp::new();
        let at = dc::BUILTINS.iter().position(|b| b.name == "len");
        let len = interp.builtin_ids[at.expect("len")];
        interp.callables[len] = Rc::new(Callable::Native(Native {
            name: "len".to_string(),
            signature: dc::NativeSignature::native(&["thing"], 1),
            target: NativeTarget::Runtime(stack_probe),
        }));
        interp.run(std::sync::Arc::new(program)).expect("runs");
        PROBED_AT.with(std::cell::Cell::get)
    };
    on_big_stack(move || probe_at(SHALLOW).abs_diff(probe_at(DEEP)) / (DEEP - SHALLOW))
}

fn nested_calls(depth: usize) -> String {
    format!(
        "such dive much n:\n    if n == 0:\n        return len(\"x\")\n    return dive(n - 1)\nwow\nbark dive({depth})\nwow\n"
    )
}

fn nested_operators(depth: usize) -> String {
    format!(
        "bark {}len(\"x\"){}\nwow\n",
        "1 + (".repeat(depth),
        ")".repeat(depth)
    )
}

fn nested_blocks(depth: usize) -> String {
    let mut source = String::new();
    for level in 0..depth {
        source.push_str(&format!("{}if true:\n", "    ".repeat(level)));
    }
    source.push_str(&format!("{}bark len(\"x\")\nwow\n", "    ".repeat(depth)));
    source
}

/// Deep but legal programs (nesting up to `MAX_NESTING`, calls up to
/// `RECURSION_LIMIT`) must fit the stack, so each level's cost has a budget: a
/// new arm or a large local in `eval`, `exec_stmt`, or the call path that grows
/// the frame they repeat fails here. Measured at 8.4 KiB, 2.2 KiB, and 2.4 KiB
/// unoptimized; 1.6 KiB, 0.4 KiB, and 0.4 KiB optimized.
#[test]
fn each_nesting_level_stays_within_its_stack_budget() {
    let budgets: [(&str, Nest, usize, usize); 3] = [
        ("call", nested_calls, 12 * 1024, 2304),
        ("operator", nested_operators, 3584, 768),
        ("block", nested_blocks, 3584, 768),
    ];
    for (shape, nest, unoptimized, optimized) in budgets {
        let budget = if cfg!(debug_assertions) {
            unoptimized
        } else {
            optimized
        };
        let used = stack_per_level(nest);
        assert!(
            used <= budget,
            "each nested {shape} costs the interpreter {used} bytes of stack, over its budget of \
             {budget}: move the arm or local that grew into a function of its own"
        );
    }
}

/// Each snippet's outcome in one session: its echo (empty for none), or the
/// first check or runtime error's message.
fn outcomes(snippets: &[&str]) -> Vec<Result<String, String>> {
    let snippets: Vec<String> = snippets.iter().map(|s| s.to_string()).collect();
    on_big_stack(move || {
        let mut interp = Interp::new();
        let mut out = Vec::new();
        for source in &snippets {
            let source = source.as_str();
            let dc::ReplParse::Complete(script) = dc::parse_repl("repl.doge", source) else {
                panic!("snippet did not parse: {source:?}");
            };
            let checked = dc::check_snippet("repl.doge", source, &script, &interp.session_scope())
                .into_result();
            out.push(match checked {
                Err(diags) => Err(diags[0].message.clone()),
                Ok(_) => interp
                    .eval_snippet(snippet("repl.doge", source, script))
                    .map(|echo| echo.map(|value| value.to_string()).unwrap_or_default())
                    .map_err(|err| err.message),
            });
        }
        out
    })
}

fn last_outcome(snippets: &[&str]) -> Result<String, String> {
    outcomes(snippets).pop().expect("at least one snippet")
}

const OLD_A: &str =
    "many A:\n    so K = \"old\"\n    such who:\n        return self.K\n    wow\nwow\n";
const NEW_A: &str = "many A:\n    so K = \"new\"\nwow\n";

#[test]
fn a_redefined_class_leaves_the_old_ones_constants_alone() {
    let a = "such a = A()\n";
    assert_eq!(last_outcome(&[OLD_A, a, NEW_A, "a.K\n"]), Ok("old".into()));
    assert_eq!(
        last_outcome(&[OLD_A, a, NEW_A, "a.who()\n"]),
        Ok("old".into())
    );
    assert_eq!(last_outcome(&[OLD_A, a, NEW_A, "A.K\n"]), Ok("new".into()));
    assert_eq!(
        last_outcome(&[OLD_A, a, NEW_A, "A().K\n"]),
        Ok("new".into())
    );
    let bare = "many A:\n    such x:\n        return 1\n    wow\nwow\n";
    assert_eq!(last_outcome(&[OLD_A, a, bare, "a.K\n"]), Ok("old".into()));
    let parent = "many P:\n    so T = \"p-old\"\nwow\n";
    let child = "many C much P:\nwow\n";
    let new_parent = "many P:\n    so T = \"p-new\"\nwow\n";
    assert_eq!(
        last_outcome(&[parent, child, new_parent, "C.T\n"]),
        Ok("p-old".into())
    );
}

#[test]
fn a_loop_variable_or_error_name_stays_inside_its_block_in_a_session() {
    let read = last_outcome(&["for i in range(3):\n    such y = i\n", "1\n", "i\n"]);
    assert!(read.is_err_and(|err| err.contains("does not know")));
    let write = last_outcome(&["for i in range(3):\n    such y = i\n", "1\n", "i = 7\n"]);
    assert!(write.is_err());
    let handler = last_outcome(&[
        "pls\n    bonk \"x\"\noh no e!\n    such y = 1\n",
        "1\n",
        "e\n",
    ]);
    assert!(handler.is_err());
    assert_eq!(
        last_outcome(&[
            "for i in range(3):\n    such y = i\n",
            "such i = 7\n",
            "1\n",
            "i\n"
        ]),
        Ok("7".into())
    );
}

#[test]
fn a_session_constant_is_one_wherever_and_until_it_is_declared() {
    let nested = last_outcome(&["if true:\n    so Z = 1\n", "Z = 2\n"]);
    assert!(nested.is_err_and(|err| err.contains("constant")));
    assert_eq!(
        last_outcome(&["so K = 1\n", "such K = 3\n", "K = 9\n", "K\n"]),
        Ok("9".into())
    );
    assert_eq!(
        last_outcome(&["so K = 1\n", "so K = 2\n", "K\n"]),
        Ok("2".into())
    );
    let still = last_outcome(&["so K = 1\n", "so K = 2\n", "K = 9\n"]);
    assert!(still.is_err_and(|err| err.contains("constant")));
    let function = last_outcome(&[
        "so K = 1\n",
        "such K:\n    return 1\nwow\n",
        "such K = 2\n",
        "K = 3\n",
    ]);
    assert_eq!(function, Ok(String::new()));
}

#[test]
fn a_class_whose_constants_never_ran_is_forgotten() {
    let failed = "if true:\n    such q = 1 / 0\nmany K:\n    so A = 5\nwow\n";
    let read = last_outcome(&[failed, "K.A\n"]);
    assert!(read.is_err_and(|err| err.contains("does not know")));
    let older = "many K:\n    so A = 1\nwow\n";
    assert_eq!(last_outcome(&[older, failed, "K.A\n"]), Ok("1".into()));
    let no_consts =
        "if true:\n    such q = 1 / 0\nmany J:\n    such f:\n        return 2\n    wow\nwow\n";
    assert_eq!(last_outcome(&[no_consts, "J().f()\n"]), Ok("2".into()));
}
