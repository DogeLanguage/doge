use std::collections::HashSet;

use super::*;

fn span() -> Span {
    Span::default()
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
                name_spans: vec![span()],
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
                name_spans: vec![span()],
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
                name_spans: vec![span()],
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
                var_spans: vec![span()],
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
                name_spans: vec![span()],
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
                    name_spans: vec![span()],
                }],
                span: span(),
                var_spans: vec![span()],
            },
            Stmt::Try {
                body: vec![],
                err_name: "err".into(),
                handler: vec![],
                span: span(),
                err_span: span(),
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
            name_spans: vec![span()],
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
        var_spans: vec![span()],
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

fn header(required: &[&str], defaulted: &[&str], vararg: Option<&str>) -> Params {
    let param = |name: &&str, default: Option<Expr>| Param {
        name: name.to_string(),
        default,
        span: span(),
    };
    let zero = || Expr::Int {
        value: num_bigint::BigInt::from(0),
        span: span(),
    };
    Params {
        params: required
            .iter()
            .map(|name| param(name, None))
            .chain(defaulted.iter().map(|name| param(name, Some(zero()))))
            .collect(),
        vararg: vararg.map(str::to_string),
    }
}

/// A plan's slots with each default named by its parameter, for comparison.
fn slots(params: &Params, positional: usize, kwargs: &[&str]) -> Vec<String> {
    let plan = params.bind_plan(positional, kwargs).expect("binds");
    plan.slots
        .iter()
        .zip(&params.params)
        .map(|(slot, param)| match slot {
            Slot::Arg(i) => format!("arg{i}"),
            Slot::Kw(j) => format!("kw{j}"),
            Slot::Default(_) => format!("default {}", param.name),
        })
        .collect()
}

#[test]
fn bind_plan_fills_positionals_keywords_then_defaults() {
    let fixed = header(&["a", "b"], &[], None);
    assert_eq!(slots(&fixed, 2, &[]), ["arg0", "arg1"]);
    let optional = header(&["a"], &["b", "c"], None);
    assert_eq!(slots(&optional, 1, &[]), ["arg0", "default b", "default c"]);
    assert_eq!(slots(&optional, 1, &["c"]), ["arg0", "default b", "kw0"]);
    let three = header(&["a", "b", "c"], &[], None);
    assert_eq!(slots(&three, 1, &["c", "b"]), ["arg0", "kw1", "kw0"]);
    assert_eq!(slots(&three, 0, &["c", "a", "b"]), ["kw1", "kw2", "kw0"]);
}

#[test]
fn bind_plan_gathers_surplus_positionals_into_the_variadic() {
    let tally = header(&["first"], &["step"], Some("more"));
    let plan = tally.bind_plan(4, &[]).expect("binds");
    assert_eq!(plan.slots, [Slot::Arg(0), Slot::Arg(1)]);
    assert_eq!(plan.rest, Some(2..4));
    let plan = tally.bind_plan(1, &[]).expect("binds");
    assert!(matches!(plan.slots[..], [Slot::Arg(0), Slot::Default(_)]));
    assert_eq!(plan.rest, Some(1..1));
    assert_eq!(
        header(&["a"], &[], None)
            .bind_plan(1, &[])
            .expect("binds")
            .rest,
        None
    );
}

#[test]
fn bind_plan_reports_errors_in_reading_order() {
    let one = header(&["a"], &[], None);
    assert_eq!(
        one.bind_plan(2, &["zz"]),
        Err(BindError::TooMany { got: 3 })
    );
    assert_eq!(one.bind_plan(0, &[]), Err(BindError::TooFew { got: 0 }));
    let two = header(&["a", "b"], &[], None);
    assert_eq!(two.bind_plan(0, &["b"]), Err(BindError::TooFew { got: 1 }));
    let unknown = BindError::UnknownKw {
        index: 1,
        name: "zz".into(),
    };
    assert_eq!(two.bind_plan(0, &["b", "zz"]), Err(unknown));
    let repeated = BindError::Repeated {
        index: 0,
        name: "a".into(),
    };
    assert_eq!(two.bind_plan(1, &["a", "zz"]), Err(repeated));
    let twice = BindError::Repeated {
        index: 1,
        name: "b".into(),
    };
    assert_eq!(two.bind_plan(1, &["b", "b"]), Err(twice));
    let party = header(&["host"], &[], Some("guests"));
    let vararg = BindError::VarargKw {
        index: 0,
        name: "guests".into(),
    };
    assert_eq!(party.bind_plan(1, &["guests"]), Err(vararg));
}

#[test]
fn bind_error_messages_match_the_diagnostics() {
    let greet = header(&["name"], &["mood"], None);
    let message = |err: BindError| err.message("greet", &greet);
    assert_eq!(
        message(BindError::TooMany { got: 3 }),
        "greet takes 1 or 2 arguments, got 3"
    );
    assert_eq!(
        message(BindError::TooFew { got: 0 }),
        "greet takes 1 or 2 arguments, got 0"
    );
    let name = "nme".to_string();
    assert_eq!(
        message(BindError::UnknownKw { index: 0, name }),
        "greet has no parameter nme"
    );
    let name = "rest".to_string();
    assert_eq!(
        message(BindError::VarargKw { index: 0, name }),
        "rest is the many parameter and cannot be given by keyword"
    );
    let name = "name".to_string();
    assert_eq!(
        message(BindError::Repeated { index: 0, name }),
        "greet got parameter name twice"
    );
}
