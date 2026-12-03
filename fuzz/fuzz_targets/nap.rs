//! `nap.parse` never panics, and any timestamp it reads stamps back to text that
//! reads as the same instant.
#![no_main]

use doge_runtime::{nap_parse, nap_stamp, values_equal, Value};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(text) = doge_fuzz::source(data) else {
        return;
    };
    let Ok(secs) = nap_parse(&Value::str(text)) else {
        return;
    };
    let stamp = nap_stamp(&secs, &Value::None).unwrap_or_else(|err| {
        panic!(
            "{text:?} parsed to {} but does not stamp: {}",
            doge_fuzz::show(&secs),
            err.message
        )
    });
    let back = nap_parse(&stamp).expect("nap.parse reads what nap.stamp writes");
    assert!(
        values_equal(&back, &secs),
        "{text:?} -> {} -> {} -> {}",
        doge_fuzz::show(&secs),
        doge_fuzz::show(&stamp),
        doge_fuzz::show(&back)
    );
});
