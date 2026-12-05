use super::snippet;
use crate::ast::{Param, Params};
use crate::session::{ClassInfo, FuncInfo, SessionScope};
use crate::token::Span;

fn params(names: &[&str]) -> Params {
    Params {
        params: names
            .iter()
            .map(|name| Param {
                name: name.to_string(),
                default: None,
                span: Span::default(),
            })
            .collect(),
        vararg: None,
    }
}

fn func(name: &str, args: &[&str]) -> FuncInfo {
    FuncInfo {
        name: name.to_string(),
        params: params(args),
    }
}

/// A session that defined `such f much a:`, a list `xs`, `many Shibe` with
/// `init much name` and `go much n`, and imported `nerd`.
fn session() -> SessionScope {
    SessionScope {
        globals: ["f", "xs", "Shibe", "nerd"].map(String::from).to_vec(),
        funcs: vec![func("f", &["a"])],
        classes: vec![ClassInfo {
            name: "Shibe".to_string(),
            parent: None,
            methods: vec![func("init", &["name"]), func("go", &["n"])],
            consts: Vec::new(),
        }],
        modules: vec![("nerd".to_string(), crate::stdlib::module("nerd").unwrap())],
        ..SessionScope::default()
    }
}

#[test]
fn a_session_function_call_is_arity_checked() {
    let diag = snippet("f(1, 2)\n", &session()).unwrap_err();
    assert_eq!(diag.headline(), "very args. much wrong.");
    assert_eq!(diag.message, "f takes 1 argument, got 2");
    assert!(snippet("f(a = 1)\n", &session()).is_ok());
}

#[test]
fn a_keyword_on_a_session_value_method_is_rejected() {
    let diag = snippet("xs.append(x = 1)\n", &session()).unwrap_err();
    assert_eq!(diag.headline(), "very keyword. much dynamic.");
}

#[test]
fn a_session_constructor_and_module_are_checked() {
    let ctor = snippet("Shibe()\n", &session()).unwrap_err();
    assert_eq!(ctor.message, "Shibe takes 1 argument, got 0");
    let member = snippet("nerd.sqrt(1, 2)\n", &session()).unwrap_err();
    assert_eq!(member.message, "nerd.sqrt takes 1 argument, got 2");
}

#[test]
fn super_resolves_against_a_session_parent() {
    let src =
        "many Puppy much Shibe:\n    such go much n:\n        return super.go()\n    wow\nwow\n";
    let diag = snippet(src, &session()).unwrap_err();
    assert_eq!(diag.message, "Shibe.go takes 1 argument, got 0");
}

#[test]
fn a_snippet_redefinition_replaces_the_session_definition() {
    assert!(snippet(
        "such f much a, b:\n    return a\nwow\nf(1, 2)\n",
        &session()
    )
    .is_ok());
    assert!(snippet("such f = len\nf(thing = 1)\n", &session()).is_err());
    assert!(snippet("such nerd = 1\n", &session()).is_ok());
}
