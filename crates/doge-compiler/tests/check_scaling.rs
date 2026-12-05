//! `doge check` stays linear in the number of bindings in one scope: a pass that
//! rescans the scope per binding turns a long generated script into minutes.

use std::fmt::Write;
use std::time::{Duration, Instant};

const BINDINGS: usize = 40_000;
const LOCALS: usize = 10_000;
/// Linear checking takes about a second here even unoptimized on a loaded
/// machine; a pass quadratic in the bindings takes over a minute.
const BUDGET: Duration = Duration::from_secs(20);

fn many_bindings() -> String {
    let mut source = String::new();
    for i in 0..BINDINGS {
        let _ = writeln!(source, "such v{i} = {i}");
    }
    source.push_str("such f:\n    such w0 = 0\n");
    for i in 1..LOCALS {
        let _ = writeln!(source, "    such w{i} = w{} + 1", i - 1);
    }
    let _ = writeln!(
        source,
        "    return w{}\nwow\nbark f() + v0\nwow",
        LOCALS - 1
    );
    source
}

#[test]
fn check_time_is_linear_in_bindings() {
    let source = many_bindings();
    let started = Instant::now();
    std::thread::Builder::new()
        .stack_size(doge_compiler::FRONT_END_STACK_BYTES)
        .spawn(move || {
            let program = doge_compiler::load("many.doge", &source).expect("the script loads");
            let diags = doge_compiler::check_program(&program);
            assert!(!diags.has_errors(), "{}", diags.render());
        })
        .expect("spawn the check thread")
        .join()
        .expect("the check thread finishes");
    let took = started.elapsed();
    assert!(
        took < BUDGET,
        "checking {BINDINGS} top-level bindings and {LOCALS} locals took {took:?}"
    );
}
