//! Invariants shared by the fuzz targets. A violated invariant panics, which
//! libFuzzer reports as a crash with the input that caused it.

use doge_compiler::Diagnostic;
use doge_runtime::{try_values_equal, Value};

pub const PATH: &str = "fuzz.doge";

/// D7: the front end recurses once per nesting level on the caller's stack, so a
/// deep enough input overflows it and every Doge target would stop at that one
/// known crash. Inputs nested past this are skipped until D7 is fixed; then set
/// it to `None` so the fuzzers hunt for stack overflows again.
pub const KNOWN_NESTING_LIMIT: Option<usize> = Some(100);

/// Doge source is text: a non-UTF-8 input is skipped, as `doge` refuses it
/// before lexing, and so is one past [`KNOWN_NESTING_LIMIT`].
pub fn source(data: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(data).ok()?;
    match KNOWN_NESTING_LIMIT {
        Some(limit) if nesting(text) > limit => None,
        _ => Some(text),
    }
}

/// An upper bound on how deeply the parser recurses for `text`: open brackets
/// carried across lines, plus each line's indentation and its operators that
/// nest (unary `-`, `~`, `not`, right-associative `**`, chained `if`).
fn nesting(text: &str) -> usize {
    let mut brackets: usize = 0;
    let mut deepest = 0;
    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        let operators = line.matches(['-', '~', '*']).count()
            + line.matches("not").count()
            + line.matches("if").count();
        for byte in line.bytes() {
            match byte {
                b'(' | b'[' | b'{' => brackets += 1,
                b')' | b']' | b'}' => brackets = brackets.saturating_sub(1),
                _ => {}
            }
            deepest = deepest.max(brackets + indent + operators);
        }
    }
    deepest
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

/// `==` on parsed values, which nest far less than the equality walk's limit.
pub fn equal(a: &Value, b: &Value) -> bool {
    try_values_equal(a, b).expect("parsed values compare")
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
