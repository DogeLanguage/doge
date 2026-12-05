//! Class bodies (constants, an empty body, a parent from a module) and import
//! aliases.

use super::*;

#[test]
fn object_body_holds_constants_and_may_be_empty() {
    let script = parse_ok("many P:\n    so ORIGIN = 0\n    such go:\n        bark 1\n    wow\nwow\nmany Q:\nwow\nwow\n");
    match &script.stmts[..] {
        [Stmt::ObjDef {
            methods, consts, ..
        }, Stmt::ObjDef {
            methods: none,
            consts: nothing,
            ..
        }] => {
            assert_eq!(methods.len(), 1);
            assert!(matches!(&consts[..], [Stmt::ConstDecl { name, .. }] if name == "ORIGIN"));
            assert!(none.is_empty() && nothing.is_empty());
        }
        other => panic!("expected two ObjDefs, got {other:?}"),
    }
}

#[test]
fn import_takes_an_alias() {
    let script = parse_ok("so nerd aka n\nso \"lib/shibe-math.doge\" aka shibe\nwow\n");
    match &script.stmts[..] {
        [Stmt::Import {
            module,
            alias: Some(alias),
            path: None,
            ..
        }, Stmt::Import {
            module: second,
            alias: Some(by_path),
            path: Some(_),
            ..
        }] => {
            assert_eq!((module.as_str(), alias.of.as_str()), ("n", "nerd"));
            assert_eq!(
                (second.as_str(), by_path.of.as_str()),
                ("shibe", "shibe-math")
            );
        }
        other => panic!("expected two imports, got {other:?}"),
    }
    let err = parse_err("so nerd aka\nwow\n");
    assert_eq!(err.headline(), "very alias. much missing.");
    let err = parse_err("so \"lib/shibe-math.doge\"\nwow\n");
    assert!(err.message.contains("plain name"), "{}", err.message);
}

#[test]
fn a_parent_may_come_from_a_module() {
    let src = "many Square much shapes.Shape:\nwow\nwow\n";
    let moduled = parse_ok(src);
    match &moduled.stmts[0] {
        Stmt::ObjDef {
            parent: Some(parent),
            methods,
            consts,
            ..
        } => {
            assert_eq!(parent.module.as_deref(), Some("shapes"));
            assert_eq!(parent.name, "Shape");
            assert_eq!(&src[parent.name_span().start as usize..][..5], "Shape");
            assert!(methods.is_empty() && consts.is_empty());
        }
        other => panic!("expected ObjDef, got {other:?}"),
    }
}
