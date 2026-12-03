//! The interrupt flag is process-wide, so its test runs in a process of its own
//! where no other test can be stopped by it.

use doge_compiler as dc;
use doge_interp::{interrupt, take_interrupt, Interp};

#[test]
fn an_interrupt_stops_the_run_and_cannot_be_caught() {
    let (message, pending) = std::thread::Builder::new()
        .stack_size(doge_runtime::BIG_STACK_BYTES)
        .spawn(|| {
            let source =
                "such n = 0\npls\n    while true:\n        n += 1\noh no e!\n    n = -1\n\nwow\n";
            let program = dc::load_program("test.doge", source).expect("parses and loads");
            interrupt();
            let err = Interp::new()
                .run(std::sync::Arc::new(program))
                .expect_err("the interrupt stops the loop");
            (err.message, take_interrupt())
        })
        .expect("spawns")
        .join()
        .expect("joins");
    assert_eq!(message, "interrupted");
    assert!(
        pending,
        "the interrupt stays pending until the session takes it"
    );
    assert!(!take_interrupt(), "taking the interrupt clears it");
}
