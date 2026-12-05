//! `json.parse` never panics on any text, in both number modes, and whatever it
//! accepts round-trips through `json.emit`.
#![no_main]

use doge_runtime::{json_emit, json_parse, Value};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((mode, text)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(text) else {
        return;
    };
    let opts = if mode % 2 == 0 {
        Value::None
    } else {
        Value::dict_from_pairs(vec![(Value::str("numbers"), Value::str("decimal"))])
            .expect("a Str-keyed Dict")
    };
    if let Ok(value) = json_parse(&Value::str(text), &opts) {
        doge_fuzz::round_trips(&value, json_emit, &|emitted| json_parse(emitted, &opts));
    }
});
