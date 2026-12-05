//! Invariants shared by the fuzz targets. A violated invariant panics, which
//! libFuzzer reports as a crash with the input that caused it.

use doge_compiler::{Diagnostic, Diagnostics};
use doge_runtime::{try_values_equal, NoHooks, Value};

pub const PATH: &str = "fuzz.doge";

/// Doge source is text: a non-UTF-8 input is skipped, as `doge` refuses it
/// before lexing. Any nesting depth is fair game: the front end reports E0212
/// past its limit instead of recursing.
pub fn source(data: &[u8]) -> Option<&str> {
    std::str::from_utf8(data).ok()
}

/// Run a front-end pass on a thread with the stack `doge` gives the front end,
/// as every command and the language server do.
pub fn on_front_end_stack<T: Send>(run: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(doge_compiler::FRONT_END_STACK_BYTES)
            .spawn_scoped(scope, run)
            .expect("spawn a front-end thread")
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// Every diagnostic in a report passes [`sane_diagnostic`].
pub fn sane_diagnostics(diags: &Diagnostics, source: &str) {
    assert!(!diags.is_empty(), "a failed run reports nothing");
    for diag in diags {
        sane_diagnostic(diag, source);
    }
    diags.render();
}

/// Every diagnostic points at a real line of the input and renders without panicking.
pub fn sane_diagnostic(diag: &Diagnostic, source: &str) {
    let lines = doge_compiler::split_source_lines(source).len().max(1);
    assert!(
        diag.span.line >= 1 && diag.span.line as usize <= lines + 1,
        "diagnostic line {} outside the {lines}-line input: {}",
        diag.span.line,
        diag.render()
    );
    assert!(diag.span.col >= 1, "diagnostic column 0: {}", diag.render());
    let rendered = diag.render();
    assert!(rendered.contains(&diag.message), "render drops the message");
}

/// `==` on parsed values, which nest far less than the equality walk's limit and
/// hold no objects, so no hook runs.
pub fn equal(a: &Value, b: &Value) -> bool {
    try_values_equal(a, b, &mut NoHooks).expect("parsed values compare")
}

/// What `bark` would print, so a mismatch report is readable.
pub fn show(value: &Value) -> String {
    value.to_string()
}

/// A parsed document emits, and the emitted text parses back to an equal value
/// that emits identically (emit is canonical).
pub fn round_trips(
    value: &Value,
    emit: fn(&Value) -> doge_runtime::DogeResult,
    parse: &dyn Fn(&Value) -> doge_runtime::DogeResult,
) {
    let Ok(emitted) = emit(value) else {
        return;
    };
    let back = parse(&emitted).unwrap_or_else(|err| {
        panic!(
            "emitted text {} fails to parse: {}",
            show(&emitted),
            err.message
        )
    });
    assert!(
        equal(&back, value),
        "{} parsed back as {}",
        show(value),
        show(&back)
    );
    let again = emit(&back).expect("a value that emitted once emits again");
    assert_eq!(show(&again), show(&emitted), "emit is not canonical");
}
