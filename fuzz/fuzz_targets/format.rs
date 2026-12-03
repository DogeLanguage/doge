//! `doge fmt` is idempotent and never changes meaning: the formatted script
//! parses to the same tree, and formatting fails only on a script that does not
//! parse.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(source) = doge_fuzz::source(data) else {
        return;
    };
    doge_fuzz::on_front_end_stack(|| formats_faithfully(source));
});

fn formats_faithfully(source: &str) {
    let parsed = doge_compiler::parse(doge_fuzz::PATH, source);
    let formatted = match doge_compiler::format(doge_fuzz::PATH, source) {
        Ok(formatted) => formatted,
        Err(diags) => {
            assert!(
                parsed.is_err(),
                "a script that parses failed to format:\n{}",
                diags.render()
            );
            return;
        }
    };
    let before = parsed.expect("format succeeds only on a script that parses");
    let after = doge_compiler::parse(doge_fuzz::PATH, &formatted)
        .unwrap_or_else(|diags| panic!("formatted output does not parse:\n{}", diags.render()));
    assert_eq!(
        doge_compiler::dump(&before),
        doge_compiler::dump(&after),
        "formatting changed the meaning"
    );
    let again = doge_compiler::format(doge_fuzz::PATH, &formatted)
        .unwrap_or_else(|diags| panic!("formatted output does not format:\n{}", diags.render()));
    assert_eq!(again, formatted, "formatting is not idempotent");
}
