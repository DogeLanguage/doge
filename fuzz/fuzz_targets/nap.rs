//! `nap.parse` never panics, and any timestamp it reads stamps back to text that
//! reads as the same instant floored to a whole second, as `nap.stamp` writes.
//! RFC 3339 lets a local year 0000 or 9999 with an offset name an instant just
//! outside those years in UTC; `nap.stamp` refuses exactly those with a
//! `ValueError`.
#![no_main]

use doge_runtime::{nap_parse, nap_stamp, ErrorKind, Value};
use libfuzzer_sys::fuzz_target;

/// 0000-01-01T00:00:00Z and 9999-12-31T23:59:59Z in Unix seconds.
const STAMP_RANGE: std::ops::RangeInclusive<f64> = -62_167_219_200.0..=253_402_300_799.0;

fuzz_target!(|data: &[u8]| {
    let Some(text) = doge_fuzz::source(data) else {
        return;
    };
    let Ok(secs) = nap_parse(&Value::str(text)) else {
        return;
    };
    let Value::Float(exact) = secs else {
        panic!("nap.parse returned {} for {text:?}", doge_fuzz::show(&secs))
    };
    let whole = exact.floor();
    let stamp = match nap_stamp(&secs, &Value::None) {
        Ok(stamp) => stamp,
        Err(err) if err.kind == ErrorKind::ValueError && !STAMP_RANGE.contains(&whole) => return,
        Err(err) => panic!(
            "{text:?} parsed to {} but does not stamp: {}",
            doge_fuzz::show(&secs),
            err.message
        ),
    };
    let back = nap_parse(&stamp).expect("nap.parse reads what nap.stamp writes");
    assert!(
        doge_fuzz::equal(&back, &Value::Float(whole)),
        "{text:?} -> {} -> {} -> {}",
        doge_fuzz::show(&secs),
        doge_fuzz::show(&stamp),
        doge_fuzz::show(&back)
    );
});
