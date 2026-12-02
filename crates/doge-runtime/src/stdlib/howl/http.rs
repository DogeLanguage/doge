//! The HTTP(S) client half of `howl`: `get`, `post`, and `request`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crate::args::{needs, str_arg};
use crate::error::{DogeError, DogeResult};
use crate::ordered_map::OrderedMap;
use crate::value::Value;

/// How long an HTTP(S) request may run before it is a catchable IOError, so a
/// script can never hang forever on a stalled server. Raw TCP reads block forever
/// unless a script opts in with `howl.set_timeout`.
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// The HTTP methods `howl.request` accepts (case-insensitive). Anything else is a
/// catchable ValueError, so a typo never reaches the transport as a strange verb.
const HTTP_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// `howl.get(url)` — HTTP(S) GET. Returns a Dict `{"status": Int, "body": Str}`.
/// A non-2xx response is returned like any other (its status and body); only a
/// transport, TLS, or timeout failure is a catchable IOError.
pub fn howl_get(url: &Value) -> DogeResult {
    let url = str_arg("howl.get", url)?;
    request_result(url, agent().get(url).call())
}

/// `howl.post(url, body)` — HTTP(S) POST of `body` as `text/plain; charset=utf-8`.
/// Same return shape and error rule as [`howl_get`].
pub fn howl_post(url: &Value, body: &Value) -> DogeResult {
    let url = str_arg("howl.post", url)?;
    let body = str_arg("howl.post", body)?;
    request_result(
        url,
        agent()
            .post(url)
            .set("Content-Type", "text/plain; charset=utf-8")
            .send_string(body),
    )
}

/// `howl.request(method, url, opts)` — the general HTTP(S) client. `method` is one
/// of [`HTTP_METHODS`] (case-insensitive). `opts` is a Dict (or `none` for no
/// options) with optional keys `"headers"` (a Dict of Str→Str) and `"body"` (a Str,
/// sent UTF-8, or Bytes, sent raw); any other key is a ValueError. Same return
/// shape and transport-error rule as [`howl_get`], with response headers included.
pub fn howl_request(method: &Value, url: &Value, opts: &Value) -> DogeResult {
    let method = str_arg("howl.request", method)?.to_ascii_uppercase();
    if !HTTP_METHODS.contains(&method.as_str()) {
        return Err(DogeError::value_error(format!(
            "unknown HTTP method {method:?}, expected one of {}",
            HTTP_METHODS.join(", ")
        )));
    }
    let url = str_arg("howl.request", url)?;

    let opts = opts_dict(opts)?;
    let mut request = agent().request(&method, url);
    let mut body: Option<Value> = None;
    if let Some(opts) = &opts {
        let opts = opts.borrow();
        for (key, value) in opts.iter() {
            match key.as_str() {
                "headers" => {
                    for (name, header) in headers_dict(value)?.borrow().iter() {
                        let Value::Str(header) = header else {
                            return Err(needs(
                                format_args!("howl.request header {name:?}"),
                                "a Str value",
                                header,
                            ));
                        };
                        request = request.set(name, header);
                    }
                }
                "body" => body = Some(value.clone()),
                other => {
                    return Err(DogeError::value_error(format!(
                        "howl.request got an unknown option {other:?}, expected \"headers\" or \"body\""
                    )));
                }
            }
        }
    }

    let sent = match &body {
        None | Some(Value::None) => request.call(),
        Some(Value::Str(text)) => request.send_string(text),
        Some(Value::Bytes(bytes)) => request.send_bytes(bytes),
        Some(other) => return Err(needs("howl.request body", "a Str or Bytes", other)),
    };
    request_result(url, sent)
}

/// The `opts` argument as a borrowable Dict, or `None` when options are omitted
/// (`none`). Any other type is a catchable TypeError.
fn opts_dict(opts: &Value) -> DogeResult<Option<Rc<RefCell<OrderedMap>>>> {
    match opts {
        Value::None => Ok(None),
        Value::Dict(entries) => Ok(Some(Rc::clone(entries))),
        _ => Err(DogeError::type_error(format!(
            "howl.request options need a Dict, got {}",
            opts.describe()
        ))),
    }
}

/// The `"headers"` option as a borrowable Dict, or a catchable TypeError.
fn headers_dict(value: &Value) -> DogeResult<&Rc<RefCell<OrderedMap>>> {
    match value {
        Value::Dict(entries) => Ok(entries),
        _ => Err(DogeError::type_error(format!(
            "howl.request headers need a Dict, got {}",
            value.describe()
        ))),
    }
}

/// The shared HTTP agent: rustls TLS with a fixed request timeout.
fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(HTTP_TIMEOUT).build()
}

/// Turn a ureq call result into the `{"status", "body"}` Dict. A non-2xx status
/// (`Error::Status`) is a normal result, not an error; every other ureq error is a
/// catchable IOError worded without any Rust type names leaking through.
fn request_result(url: &str, result: Result<ureq::Response, ureq::Error>) -> DogeResult {
    match result {
        Ok(response) => response_dict(response),
        Err(ureq::Error::Status(_, response)) => response_dict(response),
        Err(ureq::Error::Transport(transport)) => Err(DogeError::io_error(format!(
            "cannot fetch {url}: {}",
            transport.message().unwrap_or("the request failed")
        ))),
    }
}

/// Build the response Dict `{"status", "body", "headers"}`, reading the body as
/// text. Header names are lowercased so a script reads them case-insensitively. A
/// body that is not valid text is a catchable IOError.
fn response_dict(response: ureq::Response) -> DogeResult {
    let status = response.status() as i64;
    let mut headers = OrderedMap::new();
    for name in response.headers_names() {
        let value = response.header(&name).unwrap_or("");
        headers.insert(name.to_ascii_lowercase(), Value::str(value));
    }
    let body = response
        .into_string()
        .map_err(|err| DogeError::io_error(format!("cannot read the response: {err}")))?;
    let mut entries = OrderedMap::new();
    entries.insert("status".to_string(), Value::int(status));
    entries.insert("body".to_string(), Value::str(body));
    entries.insert("headers".to_string(), Value::dict(headers));
    Ok(Value::dict(entries))
}
