//! A REPL session through the public API, the way `doge repl` drives it.

use doge_compiler as dc;
use doge_interp::{Interp, Snippet};
use doge_runtime::Value;

fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(doge_runtime::BIG_STACK_BYTES)
        .spawn(f)
        .expect("spawns")
        .join()
        .expect("joins")
}

fn snippet(path: &str, source: &str, script: dc::Script) -> Snippet {
    let modules = dc::load_snippet_modules(
        std::path::Path::new(""),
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

const DOG: &str = "many Dog:\n    such speak:\n        return \"woof\"\n    wow\nwow\n";
const SHIBE: &str =
    "many Shibe much Dog:\n    such speak:\n        return super.speak() + \"!\"\n    wow\nwow\n";

/// Runs each snippet that checks, the way the REPL does, and reports the outcome
/// of the last: its echo, or the failure's message.
fn session_outcome(snippets: &'static [&'static str]) -> Result<String, String> {
    on_big_stack(move || {
        let mut interp = Interp::new();
        let mut outcome = Ok(String::new());
        for source in snippets {
            let dc::ReplParse::Complete(script) = dc::parse_repl("repl.doge", source) else {
                panic!("snippet did not parse: {source:?}");
            };
            outcome = match dc::check_snippet("repl.doge", source, &script, &interp.session_scope())
                .into_result()
            {
                Err(diags) => Err(diags[0].message.clone()),
                Ok(_) => match interp.eval_snippet(snippet("repl.doge", source, script)) {
                    Ok(echo) => Ok(echo.map(|v| v.repr().to_string()).unwrap_or_default()),
                    Err(err) => Err(err.message),
                },
            };
        }
        outcome
    })
}

#[test]
fn shadowing_a_parent_class_leaves_its_children_working() {
    assert_eq!(
        session_outcome(&[DOG, SHIBE, "such Dog = 5\n", "Shibe().speak()\n"]),
        Ok("\"woof!\"".to_string())
    );
    assert_eq!(
        session_outcome(&[DOG, SHIBE, "such Dog = 5\n", "Dog + 1\n"]),
        Ok("6".to_string())
    );
    const SUBCLASS: &str =
        "many Puppy much Shibe:\n    such yip:\n        return super.speak()\n    wow\nwow\n";
    assert_eq!(
        session_outcome(&[DOG, SHIBE, "such Dog = 5\n", SUBCLASS, "Puppy().yip()\n"]),
        Ok("\"woof!\"".to_string())
    );
}

#[test]
fn an_error_class_from_an_earlier_snippet_stays_an_error() {
    const GONE: &str = "many Gone much KeyError:\n    such kind:\n        return 1\n    wow\nwow\n";
    assert_eq!(
        session_outcome(&[GONE, "Gone(\"walter\").message\n"]),
        Ok("\"walter\"".to_string())
    );
    assert_eq!(
        session_outcome(&[GONE, "[Gone(), isa(Gone(), KeyError)]\n"]),
        Ok("[<Gone: Gone>, true]".to_string())
    );
}

#[test]
fn a_failed_snippet_does_not_leave_its_later_names_behind() {
    assert_eq!(
        session_outcome(&["such a = 1\nsuch b = 1 // 0\nsuch c = 3\n", "a\n"]),
        Ok("1".to_string())
    );
    assert_eq!(
        session_outcome(&["such a = 1\nsuch b = 1 // 0\nsuch c = 3\n", "b\n"]),
        Err("doge does not know the name b".to_string())
    );
    assert_eq!(
        session_outcome(&["such a = 1\nsuch b = 1 // 0\nsuch c = 3\n", "c\n"]),
        Err("doge does not know the name c".to_string())
    );
    assert_eq!(
        session_outcome(&["bark 1 // 0\nsuch f:\n    return 2\nwow\n", "f()\n"]),
        Ok("2".to_string())
    );
}

#[test]
fn the_repl_echoes_a_str_in_its_literal_form() {
    assert_eq!(
        session_outcome(&["\"a\\\"b{1}\"\n"]),
        Ok("\"a\\\"b1\"".to_string())
    );
}

#[test]
fn a_str_repr_lexes_back_to_the_same_str() {
    let samples = [
        "plain",
        "quote \" and backslash \\",
        "{hole} and } brace",
        "tab\tnew\nline\rcr\0nul\u{1b}esc\u{7f}",
        "héllo 🐶 e\u{301} \u{200b}\u{85}\u{2028}\u{feff}",
    ];
    for text in samples {
        let literal = Value::str(text).repr().to_string();
        let source = format!("{literal}\n");
        let dc::ReplParse::Complete(script) = dc::parse_repl("repr.doge", &source) else {
            panic!("{literal} does not parse");
        };
        let [dc::Stmt::ExprStmt {
            expr: dc::Expr::Str { value, .. },
        }] = script.stmts.as_slice()
        else {
            panic!("{literal} is not a plain Str literal");
        };
        assert_eq!(value, text, "{literal} reads back differently");
    }
}

#[test]
fn pack_zoom_runs_in_a_repl_session() {
    const DEFINE: &str = "so pack\nsuch base = 10\nsuch add much n:\n    return n + base\nwow\n";
    assert_eq!(
        session_outcome(&[DEFINE, "pack.fetch(pack.zoom(add, [5]))\n"]),
        Ok("15".to_string())
    );
}

#[test]
fn a_recursive_closure_holds_no_reference_to_itself() {
    const MAKE: &str = "such make:\n    such rec much n:\n        if n == 0:\n            return 0\n        return rec(n - 1)\n    wow\n    return rec\nwow\n";
    let held = on_big_stack(|| {
        let mut interp = Interp::new();
        let mut last = None;
        for source in [MAKE, "make()\n"] {
            let dc::ReplParse::Complete(script) = dc::parse_repl("repl.doge", source) else {
                panic!("snippet did not parse: {source:?}");
            };
            last = interp
                .eval_snippet(snippet("repl.doge", source, script))
                .expect("runs");
        }
        let Some(Value::Function(rec)) = last else {
            panic!("make() returns rec");
        };
        (rec.captures.len(), std::rc::Rc::strong_count(&rec))
    });
    assert_eq!(
        held,
        (0, 1),
        "rec captures nothing, so only its value holds it"
    );
}
