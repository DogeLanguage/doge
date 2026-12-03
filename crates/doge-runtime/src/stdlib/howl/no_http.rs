//! Stands in for `http.rs` when the `http` feature is off. A generated script turns
//! the feature on whenever it imports `howl`, so only a Rust program using this
//! crate without it reaches these.

use crate::error::{DogeError, DogeResult};
use crate::value::Value;

pub fn howl_get(_url: &Value) -> DogeResult {
    Err(left_out("howl.get"))
}

pub fn howl_post(_url: &Value, _body: &Value) -> DogeResult {
    Err(left_out("howl.post"))
}

pub fn howl_request(_method: &Value, _url: &Value, _opts: &Value) -> DogeResult {
    Err(left_out("howl.request"))
}

fn left_out(member: &str) -> DogeError {
    DogeError::io_error(format!(
        "{member} is not available: this program was built without howl's HTTP client"
    ))
}
