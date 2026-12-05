//! A long chain or sequence must not grow a generated statement: rustc compiles
//! a statement that holds `n` values across `n` failure exits in quadratic time,
//! so these assert that the most exits in any one statement and the deepest
//! bracket nesting stay the same from a short source to a 1000-long one.
use super::gen;

const LONG: usize = 1000;

/// The most failure exits (`?`, `break 'label`) in one statement, and the
/// deepest bracket nesting, outside string literals.
fn shape(rust: &str) -> (usize, usize) {
    let (mut most_exits, mut exits, mut depth, mut deepest) = (0, 0, 0usize, 0);
    let mut chars = rust.chars().peekable();
    let mut text = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                while let Some(s) = chars.next() {
                    match s {
                        '\\' => {
                            chars.next();
                        }
                        '"' => break,
                        _ => {}
                    }
                }
                continue;
            }
            '?' => exits += 1,
            ';' | '{' | '}' => {
                exits += text.matches("break '").count();
                most_exits = most_exits.max(exits);
                exits = 0;
                text.clear();
            }
            _ => {}
        }
        match c {
            '(' | '[' | '{' => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        text.push(c);
    }
    (most_exits, deepest)
}

/// The generated shape of `program(n)` for a short and a long `n`, which must
/// agree. The long one runs on a front-end-sized stack, as every command does.
fn assert_flat(what: &str, program: impl Fn(usize) -> String) {
    let short = shape(&gen(&program(3)));
    let long = program(LONG);
    let long = std::thread::Builder::new()
        .stack_size(crate::parser::FRONT_END_STACK_BYTES)
        .spawn(move || shape(&gen(&long)))
        .expect("spawn a front-end thread")
        .join()
        .expect("the front end finishes");
    assert_eq!(short, long, "{what}: (exits per statement, nesting) grew");
}

fn repeat(n: usize, item: &str, sep: &str) -> String {
    vec![item; n].join(sep)
}

#[test]
fn operator_chains_stay_flat() {
    assert_flat("sum", |n| format!("bark {}\nwow\n", repeat(n, "1", " + ")));
    assert_flat("mixed", |n| {
        format!("such x = 2\nbark x{}\nwow\n", " * x - 1 // x".repeat(n))
    });
    assert_flat("and", |n| {
        format!("such t = true\nbark {}\nwow\n", repeat(n, "t", " and "))
    });
    assert_flat("caught", |n| {
        format!(
            "pls\n    bark {}\noh no err!\n    bark err\nwow\n",
            repeat(n, "1", " + ")
        )
    });
}

#[test]
fn postfix_chains_stay_flat() {
    let class = "many B:\n    such f:\n        return self\n    wow\nwow\n";
    assert_flat("methods", |n| {
        format!("{class}bark B(){}\nwow\n", ".f()".repeat(n))
    });
    assert_flat("fields", |n| {
        format!(
            "{class}such b = B()\nb.me = b\nbark b{}\nwow\n",
            ".me".repeat(n)
        )
    });
    assert_flat("indexes", |n| {
        format!("such xs = [0]\nbark xs{}\nwow\n", "[0]".repeat(n))
    });
    assert_flat("calls", |n| {
        format!(
            "such f:\n    return f\nwow\nbark f{}\nwow\n",
            "()".repeat(n)
        )
    });
}

#[test]
fn sequences_of_failing_items_stay_flat() {
    let item = "xs[0]";
    assert_flat("list", |n| {
        format!("such xs = [0]\nbark [{}]\nwow\n", repeat(n, item, ", "))
    });
    assert_flat("dicts", |n| {
        let rows = (0..n).map(|i| format!("{{\"id\": {i}, \"name\": xs[0]}}"));
        let rows: Vec<String> = rows.collect();
        format!("such xs = [0]\nbark [{}]\nwow\n", rows.join(", "))
    });
    assert_flat("dict", |n| {
        let entries: Vec<String> = (0..n).map(|i| format!("\"k{i}\": xs[0]")).collect();
        format!("such xs = [0]\nbark {{{}}}\nwow\n", entries.join(", "))
    });
    assert_flat("rest args", |n| {
        format!(
            "such f much many rest:\n    return rest\nwow\nsuch xs = [0]\nbark f({})\nwow\n",
            repeat(n, item, ", ")
        )
    });
    assert_flat("method args", |n| {
        format!(
            "many B:\n    such f much many rest:\n        return rest\n    wow\nwow\nsuch xs = [0]\nbark B().f({})\nwow\n",
            repeat(n, item, ", ")
        )
    });
    assert_flat("holes", |n| {
        format!(
            "such xs = [0]\nbark \"{}\"\nwow\n",
            repeat(n, "{xs[0]}", "-")
        )
    });
}

#[test]
fn a_two_link_chain_is_one_statement_per_link() {
    let out = gen("such xs = [1]\nbark xs[0] + 1\nwow\n");
    assert!(
        out.contains("{ let mut chain = index_get(global_ref(&env.v_xs, \"xs\")?, &Value::int(0i64))?; chain = add(&chain, &Value::int(1i64), &mut NoHooks)?; chain }"),
        "{out}"
    );
}
