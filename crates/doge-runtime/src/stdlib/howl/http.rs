use std::cell::RefCell;
use std::io::{self, Read};
use std::rc::Rc;
use std::time::Duration;

use ureq::ErrorKind;

use crate::args::{needs, str_arg};
use crate::error::{DogeError, DogeResult};
use crate::ordered_map::OrderedMap;
use crate::value::Value;

/// Bounds every HTTP request so a script never hangs forever on a stalled server.
/// Raw TCP reads, by contrast, block until a script opts in with
/// `howl.set_timeout`.
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// A response body longer than this is refused rather than held in memory.
const MAX_BODY_BYTES: u64 = 10 * 1024 * 1024;

/// Matched case-insensitively. Any other method is a catchable `ValueError`, so a
/// typo never reaches the transport as a strange verb.
const HTTP_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// Returns `{"status": Int, "body": Str}`. A non-2xx response is a normal result;
/// only a transport, TLS, or timeout failure is a catchable `IOError`.
pub fn howl_get(url: &Value) -> DogeResult {
    let url = str_arg("howl.get", url)?;
    request_result(url, agent().get(url).call())
}

/// Sends `body` as `text/plain; charset=utf-8`. Same return shape and error rule
/// as [`howl_get`].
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

/// `opts` is a Dict or `none`, with optional keys `"headers"` (Dict of Str to Str)
/// and `"body"` (Str sent as UTF-8, or Bytes sent raw); any other key is a
/// `ValueError`. Same return shape and error rule as [`howl_get`], plus the
/// response headers.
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

fn opts_dict(opts: &Value) -> DogeResult<Option<Rc<RefCell<OrderedMap>>>> {
    match opts {
        Value::None => Ok(None),
        Value::Dict(entries) => Ok(Some(Rc::clone(entries))),
        _ => Err(needs("howl.request", "a Dict for its options", opts)),
    }
}

fn headers_dict(value: &Value) -> DogeResult<&Rc<RefCell<OrderedMap>>> {
    match value {
        Value::Dict(entries) => Ok(entries),
        _ => Err(needs("howl.request", "a Dict for its headers", value)),
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(HTTP_TIMEOUT).build()
}

/// A non-2xx status (`Error::Status`) is a normal result. A malformed URL is a
/// `ValueError` and every other failure an `IOError`, in plain words, never the
/// HTTP client's own wording.
fn request_result(url: &str, result: Result<ureq::Response, ureq::Error>) -> DogeResult {
    match result {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response_dict(url, response),
        Err(ureq::Error::Transport(transport)) => Err(transport_error(url, &transport)),
    }
}

fn transport_error(url: &str, transport: &ureq::Transport) -> DogeError {
    let source = std::error::Error::source(transport);
    let problem = match transport.kind() {
        ErrorKind::InvalidUrl if !url.contains("://") => {
            return DogeError::value_error(format!(
                "{url:?} is not a full URL: it needs a scheme and host, like https://example.com"
            ));
        }
        ErrorKind::InvalidUrl => match source {
            Some(reason) => format!("the URL is not valid ({reason})"),
            None => "the URL is not valid".to_string(),
        },
        ErrorKind::UnknownScheme => "howl speaks only http:// and https://".to_string(),
        ErrorKind::Dns => "the host name could not be found".to_string(),
        ErrorKind::ConnectionFailed => match source.and_then(|e| e.downcast_ref::<io::Error>()) {
            Some(err) => format!("could not connect: {}", connection_problem(err)),
            None => "could not connect".to_string(),
        },
        ErrorKind::TooManyRedirects => "the server redirected too many times".to_string(),
        ErrorKind::BadStatus | ErrorKind::BadHeader => {
            "the server's reply is not valid HTTP".to_string()
        }
        ErrorKind::Io => match source.and_then(|e| e.downcast_ref::<io::Error>()) {
            Some(err) => connection_problem(err),
            None => "the connection failed".to_string(),
        },
        _ => "the request failed".to_string(),
    };
    let message = format!("cannot fetch {url}: {problem}");
    match transport.kind() {
        ErrorKind::InvalidUrl | ErrorKind::UnknownScheme => DogeError::value_error(message),
        _ => DogeError::io_error(message),
    }
}

/// The operating system's own words when it gave the error; otherwise a fixed
/// phrase, because other errors (TLS among them) can carry Rust type names.
fn connection_problem(err: &io::Error) -> String {
    if err.raw_os_error().is_some() {
        return err.to_string();
    }
    match err.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => format!(
            "the server did not answer within {} seconds",
            HTTP_TIMEOUT.as_secs()
        ),
        io::ErrorKind::InvalidData => "the secure (TLS) connection could not be set up".to_string(),
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::BrokenPipe => "the connection was cut off".to_string(),
        _ => "the connection failed".to_string(),
    }
}

/// Header names are lowercased so a script reads them case-insensitively. The
/// body is read as text, any invalid UTF-8 becoming U+FFFD, up to
/// `MAX_BODY_BYTES`; a longer body is an `IOError`.
fn response_dict(url: &str, response: ureq::Response) -> DogeResult {
    let status = response.status() as i64;
    let mut headers = OrderedMap::new();
    for name in response.headers_names() {
        let value = response.header(&name).unwrap_or("");
        headers.insert(name.to_ascii_lowercase(), Value::str(value));
    }
    let unreadable = |problem: String| {
        DogeError::io_error(format!("cannot read the response from {url}: {problem}"))
    };
    let mut body = Vec::new();
    response
        .into_reader()
        .take(MAX_BODY_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|err| unreadable(connection_problem(&err)))?;
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err(unreadable(format!(
            "the body is larger than {} MiB, the most howl reads",
            MAX_BODY_BYTES / (1024 * 1024)
        )));
    }
    let mut entries = OrderedMap::new();
    entries.insert("status".to_string(), Value::int(status));
    entries.insert(
        "body".to_string(),
        Value::str(String::from_utf8_lossy(&body)),
    );
    entries.insert("headers".to_string(), Value::dict(headers));
    Ok(Value::dict(entries))
}
