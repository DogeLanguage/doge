use std::collections::HashSet;

use super::*;

fn span() -> Span {
    Span { line: 1, col: 1 }
}

#[test]
fn dump_pins_the_tree_shape() {
    let script = Script {
        stmts: vec![
            Stmt::Decl {
                names: vec!["age".into()],
                rest: None,
                expr: Expr::Int {
                    value: num_bigint::BigInt::from(7),
                    span: span(),
                },
                span: span(),
            },
            Stmt::Bark {
                expr: Expr::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(Expr::Str {
                        value: "age is ".into(),
                        span: span(),
                    }),
                    rhs: Box::new(Expr::Ident {
                        name: "age".into(),
                        span: span(),
                    }),
                    span: span(),
                },
                span: span(),
            },
        ],
    };

    let expected = "\
Script
  Decl age
    Int 7
  Bark
    Binary +
      Str \"age is \"
      Ident age
";
    assert_eq!(dump(&script), expected);
}

#[test]
fn dump_pins_the_destructuring_shape() {
    let script = Script {
        stmts: vec![
            Stmt::Decl {
                names: vec!["a".into()],
                rest: Some("rest".into()),
                expr: Expr::Ident {
                    name: "xs".into(),
                    span: span(),
                },
                span: span(),
            },
            Stmt::Assign {
                targets: vec![
                    Expr::Ident {
                        name: "p".into(),
                        span: span(),
                    },
                    Expr::Ident {
                        name: "q".into(),
                        span: span(),
                    },
                ],
                rest: None,
                expr: Expr::List {
                    items: vec![
                        Expr::Ident {
                            name: "q".into(),
                            span: span(),
                        },
                        Expr::Ident {
                            name: "p".into(),
                            span: span(),
                        },
                    ],
                    span: span(),
                },
                op: None,
                flavored: false,
                span: span(),
            },
        ],
    };

    let expected = "\
Script
  Decl a, many rest
    Ident xs
  Assign
    target
      Ident p
    target
      Ident q
    value
      List
        Ident q
        Ident p
";
    assert_eq!(dump(&script), expected);
}

#[test]
fn hoisted_names_include_destructuring_targets_and_collectors() {
    let script = Script {
        stmts: vec![
            Stmt::Decl {
                names: vec!["a".into(), "b".into()],
                rest: None,
                expr: Expr::Ident {
                    name: "xs".into(),
                    span: span(),
                },
                span: span(),
            },
            Stmt::For {
                vars: vec!["k".into()],
                rest: Some("rest".into()),
                iter: Expr::Ident {
                    name: "ys".into(),
                    span: span(),
                },
                body: vec![],
                span: span(),
            },
        ],
    };

    assert_eq!(hoisted_names(&script.stmts), vec!["a", "b", "k", "rest"]);
}

#[test]
fn hoisted_names_are_first_seen_order_and_unique() {
    let script = Script {
        stmts: vec![
            Stmt::Decl {
                names: vec!["a".into()],
                rest: None,
                expr: Expr::Int {
                    value: num_bigint::BigInt::from(1),
                    span: span(),
                },
                span: span(),
            },
            Stmt::For {
                vars: vec!["b".into()],
                rest: None,
                iter: Expr::Ident {
                    name: "a".into(),
                    span: span(),
                },
                body: vec![Stmt::Decl {
                    names: vec!["a".into()],
                    rest: None,
                    expr: Expr::Int {
                        value: num_bigint::BigInt::from(2),
                        span: span(),
                    },
                    span: span(),
                }],
                span: span(),
            },
            Stmt::Try {
                body: vec![],
                err_name: "err".into(),
                handler: vec![],
                span: span(),
            },
        ],
    };

    assert_eq!(hoisted_names(&script.stmts), vec!["a", "b", "err"]);
}

#[test]
fn for_each_child_block_skips_nested_function_bodies() {
    // A function nested in a for-loop body: the walker visits the loop body but
    // not the function's own body.
    let funcdef = Stmt::FuncDef {
        name: "inner".into(),
        params: Params::default(),
        body: vec![Stmt::Decl {
            names: vec!["hidden".into()],
            rest: None,
            expr: Expr::Int {
                value: num_bigint::BigInt::from(0),
                span: span(),
            },
            span: span(),
        }],
        span: span(),
    };
    let loop_stmt = Stmt::For {
        vars: vec!["i".into()],
        rest: None,
        iter: Expr::List {
            items: vec![],
            span: span(),
        },
        body: vec![funcdef.clone()],
        span: span(),
    };

    let mut blocks = 0;
    for_each_child_block(&loop_stmt, &mut |body| {
        blocks += 1;
        assert_eq!(body.len(), 1);
    });
    assert_eq!(blocks, 1);

    let mut inner_blocks = 0;
    for_each_child_block(&funcdef, &mut |_| inner_blocks += 1);
    assert_eq!(inner_blocks, 0);
}

fn parsed(source: &str) -> Script {
    crate::parser::parse("test.doge", source).expect("parses")
}

fn names(items: &[&str]) -> HashSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn child_funcdefs_cross_blocks_but_not_function_bodies() {
    let script = parsed(
        "such outer:\n    if yes:\n        such a:\n            such hidden:\n                return 1\n            wow\n            return 1\n        wow\n    such b much x:\n        return x\n    wow\n    return 0\nwow\nwow\n",
    );
    let outer = FuncDefRef::of(&script.stmts[0]).expect("a function");
    let children: Vec<&str> = child_funcdefs(outer.body).iter().map(|c| c.name).collect();
    assert_eq!(children, vec!["a", "b"]);
}

#[test]
fn capture_layout_binds_self_first_for_a_method_only() {
    let script = parsed("such f much a, many rest:\n    return a\nwow\nwow\n");
    let def = FuncDefRef::of(&script.stmts[0]).expect("a function");
    let method = capture_layout(def.params, true, def.body, &HashSet::new());
    assert_eq!(method.binding, vec!["self", "a", "rest"]);
    let plain = capture_layout(def.params, false, def.body, &HashSet::new());
    assert_eq!(plain.binding, vec!["a", "rest"]);
}

#[test]
fn capture_layout_captures_only_enclosing_cells_in_sorted_order() {
    let script = parsed("such f much n:\n    return n + zed + alpha + global\nwow\nwow\n");
    let def = FuncDefRef::of(&script.stmts[0]).expect("a function");
    let layout = capture_layout(def.params, false, def.body, &names(&["zed", "alpha", "n"]));
    assert_eq!(layout.captures, vec!["alpha", "zed"]);
    assert_eq!(layout.cell_names, names(&["alpha", "zed"]));
}

#[test]
fn capture_layout_cells_nested_names_and_captured_locals() {
    let script = parsed(
        "such make much start:\n    such count = start\n    such unused = 0\n    such bump:\n        very count = count + 1\n        return count\n    wow\n    return bump\nwow\nwow\n",
    );
    let def = FuncDefRef::of(&script.stmts[0]).expect("a function");
    let layout = capture_layout(def.params, false, def.body, &HashSet::new());
    assert!(layout.captures.is_empty());
    assert_eq!(layout.cell_names, names(&["bump", "count"]));

    let bump = child_funcdefs(def.body)[0];
    let inner = capture_layout(bump.params, false, bump.body, &layout.cell_names);
    assert_eq!(inner.captures, vec!["count"]);
}
