//! `dson.parse` never panics on any text, and whatever it accepts round-trips
//! through `dson.emit`.
#![no_main]

use doge_runtime::{dson_emit, dson_parse, Value};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(text) = doge_fuzz::source(data) else {
        return;
    };
    if let Ok(value) = dson_parse(&Value::str(text)) {
        doge_fuzz::round_trips(&value, dson_emit, &dson_parse);
    }
});
