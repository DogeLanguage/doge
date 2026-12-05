use std::cell::RefCell;
use std::io::{self, Read};
use std::rc::Rc;
use std::time::{Duration, Instant};

use ureq::ErrorKind;

use crate::args::{byte_count, needs, seconds_arg, str_arg};
use crate::display::{brief, Quoted};
use crate::error::{os_problem, DogeError, DogeResult};
use crate::interrupt::{deadline_after, off_thread};
use crate::ordered_map::OrderedMap;
use crate::value::Value;

use super::proxy::{proxy_for, PROXY_HINT};

/// Bounds every HTTP request unless `opts` says otherwise, so a script never
/// hangs forever on a stalled server. Raw TCP reads, by contrast, block until a
/// script opts in with `howl.set_timeout`.
const HTTP_TIMEOUT_SECS: u64 = 30;

/// A response body longer than this is refused rather than held in memory,
/// unless `opts` raises the cap.
const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;

/// Matched case-insensitively. Any other method is a catchable `ValueError`, so a
/// typo never reaches the transport as a strange verb.
const HTTP_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

const OPTION_KEYS: &str = "\"headers\", \"body\", \"timeout\", \"max_bytes\", or \"bytes\"";

/// The one response header that cannot be joined with commas (RFC 9110 §5.3):
/// a cookie's own value may hold one.
const SET_COOKIE: &str = "set-cookie";

/// Sent unless a request sets its own `User-Agent`.
const USER_AGENT: &str = concat!("doge/", env!("CARGO_PKG_VERSION"));

const HEADER_NAME_HINT: &str =
    "a header name is letters, digits, and !#$%&'*+-.^_`|~, with no spaces or colons";

/// How long a request may take, how much body it reads, and in which type.
struct Limits {
    timeout: Duration,
    /// The timeout as the script wrote it, for messages.
    timeout_shown: String,
    max_bytes: usize,
    bytes: bool,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            timeout: Duration::from_secs(HTTP_TIMEOUT_SECS),
            timeout_shown: HTTP_TIMEOUT_SECS.to_string(),
            max_bytes: MAX_BODY_BYTES,
            bytes: false,
        }
    }
}

/// Returns `{"status": Int, "body": Str, "headers": Dict}`. A non-2xx response is
/// a normal result; only a transport, TLS, or timeout failure is a catchable
/// `IOError`.
pub fn howl_get(url: &Value) -> DogeResult {
    let url = str_arg("howl.get", url)?;
    let limits = Limits::default();
    fetch(Hop::new("GET", url, Vec::new(), Payload::Empty), &limits)
}

/// Sends `body` as `text/plain; charset=utf-8`. Same return shape and error rule
/// as [`howl_get`].
pub fn howl_post(url: &Value, body: &Value) -> DogeResult {
    let url = str_arg("howl.post", url)?;
    let body = str_arg("howl.post", body)?;
    let limits = Limits::default();
    let headers = vec![(
        "Content-Type".to_string(),
        "text/plain; charset=utf-8".to_string(),
    )];
    let payload = Payload::Text(body.to_string());
    fetch(Hop::new("POST", url, headers, payload), &limits)
}

/// `opts` is a Dict or `none` with the optional keys `"headers"` (Dict of Str to
/// Str), `"body"` (Str sent as UTF-8, or Bytes sent raw), `"timeout"` (seconds),
/// `"max_bytes"` (the body cap), and `"bytes"` (`true` for a Bytes body); any
/// other key is a `ValueError`. Same return shape and error rule as
/// [`howl_get`].
pub fn howl_request(method: &Value, url: &Value, opts: &Value) -> DogeResult {
    let method = str_arg("howl.request", method)?.to_ascii_uppercase();
    if !HTTP_METHODS.contains(&method.as_str()) {
        return Err(DogeError::value_error(format!(
            "unknown HTTP method {}, expected one of {}",
            Quoted(&method),
            HTTP_METHODS.join(", ")
        )));
    }
    let url = str_arg("howl.request", url)?;

    let mut limits = Limits::default();
    let mut headers = Vec::new();
    let mut body: Option<Value> = None;
    if let Some(opts) = opts_dict(opts)? {
        for (key, value) in opts.borrow().iter() {
            match key.as_text().unwrap_or_default() {
                "headers" => headers = header_list(value)?,
                "body" => body = Some(value.clone()),
                "timeout" => {
                    limits.timeout = positive_seconds(value)?;
                    limits.timeout_shown = brief(value);
                }
                "max_bytes" => limits.max_bytes = byte_count("howl.request max_bytes", value)?,
                "bytes" => match value {
                    Value::Bool(flag) => limits.bytes = *flag,
                    other => return Err(needs("howl.request bytes option", "a Bool", other)),
                },
                _ => {
                    return Err(DogeError::value_error(format!(
                        "howl.request got an unknown option {key}, expected {OPTION_KEYS}"
                    )));
                }
            }
        }
    }

    let payload = match &body {
        None | Some(Value::None) => Payload::Empty,
        Some(Value::Str(text)) => Payload::Text(text.to_string()),
        Some(Value::Bytes(bytes)) => Payload::Raw(bytes.to_vec()),
        Some(other) => return Err(needs("howl.request body", "a Str or Bytes", other)),
    };
    fetch(Hop::new(&method, url, headers, payload), &limits)
}

fn positive_seconds(value: &Value) -> DogeResult<Duration> {
    let timeout = seconds_arg("howl.request timeout", value)?;
    if timeout.is_zero() {
        return Err(DogeError::value_error(format!(
            "howl.request needs a positive timeout in seconds, got {}",
            brief(value)
        )));
    }
    Ok(timeout)
}

fn opts_dict(opts: &Value) -> DogeResult<Option<Rc<RefCell<OrderedMap>>>> {
    match opts {
        Value::None => Ok(None),
        Value::Dict(entries) => Ok(Some(Rc::clone(entries))),
        _ => Err(needs("howl.request", "a Dict for its options", opts)),
    }
}

/// Each header checked against RFC 9110 before anything is sent, so a bad one
/// is the script's `ValueError`, never a garbled request or an injected line.
fn header_list(value: &Value) -> DogeResult<Vec<(String, String)>> {
    let entries = match value {
        Value::Dict(entries) => entries.borrow(),
        _ => return Err(needs("howl.request", "a Dict for its headers", value)),
    };
    let mut headers = Vec::with_capacity(entries.len());
    for (key, header) in entries.iter() {
        let Some(name) = key.as_text() else {
            return Err(needs("howl.request", "Str header names", &key.to_value()));
        };
        let Value::Str(header) = header else {
            return Err(needs(
                format_args!("howl.request header {key}"),
                "a Str value",
                header,
            ));
        };
        check_header(name, header)?;
        headers.push((name.to_string(), header.to_string()));
    }
    Ok(headers)
}

/// A name is an RFC 9110 token; a value is visible ASCII, spaces and tabs.
fn check_header(name: &str, value: &str) -> DogeResult<()> {
    let is_token_char = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
    if name.is_empty() || !name.chars().all(is_token_char) {
        return Err(DogeError::value_error(format!(
            "howl.request header {} is not a valid header name",
            Quoted(name)
        ))
        .with_hint(HEADER_NAME_HINT));
    }
    let problem = value.chars().find_map(|c| match c {
        '\r' | '\n' | '\0' => Some((
            "a line break or NUL, which would end the header early and let the rest pose as another header",
            "remove it",
        )),
        '\t' | ' '..='~' => None,
        c if c.is_ascii_control() => Some(("a control character", "remove it")),
        _ => Some((
            "a character outside ASCII, which a header cannot carry",
            "percent-encode or base64 the value",
        )),
    });
    match problem {
        Some((problem, fix)) => Err(DogeError::value_error(format!(
            "howl.request header {} has a value holding {problem}",
            Quoted(name)
        ))
        .with_hint(fix)),
        None => Ok(()),
    }
}

/// Validates the URL scheme and the proxy before ureq sees them.
fn new_request(method: &str, url: &str, timeout: Duration) -> DogeResult<ureq::Request> {
    let proxy = proxy_for(url, &|name| std::env::var(name).ok())?;
    Ok(agent(proxy.as_deref())?
        .request(method, url)
        .timeout(timeout))
}

thread_local! {
    /// One agent per proxy setting, kept for the thread's life so connections
    /// are reused across requests (keep-alive).
    static AGENTS: RefCell<Vec<(Option<String>, ureq::Agent)>> = const { RefCell::new(Vec::new()) };
}

fn agent(proxy: Option<&str>) -> DogeResult<ureq::Agent> {
    let known = AGENTS.with(|agents| {
        agents
            .borrow()
            .iter()
            .find(|(key, _)| key.as_deref() == proxy)
            .map(|(_, agent)| agent.clone())
    });
    if let Some(agent) = known {
        return Ok(agent);
    }
    let mut builder = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .redirects(0)
        .user_agent(USER_AGENT);
    if let Some(proxy) = proxy {
        let parsed = ureq::Proxy::new(proxy).map_err(|_| {
            DogeError::value_error(format!(
                "howl cannot use the proxy {} from the environment",
                Quoted(proxy)
            ))
            .with_hint(PROXY_HINT)
        })?;
        builder = builder.proxy(parsed);
    }
    let agent = builder.build();
    AGENTS.with(|agents| {
        agents
            .borrow_mut()
            .push((proxy.map(str::to_string), agent.clone()))
    });
    Ok(agent)
}

/// A response read whole on the thread that sent its request. Header names
/// are lowercase, each with every value it was sent with.
struct Reply {
    status: u16,
    headers: Vec<(String, Vec<String>)>,
    /// At most one byte past the cap, so a body over it shows.
    body: io::Result<Vec<u8>>,
}

/// The most redirects one request follows, the Fetch standard's limit.
pub(super) const MAX_REDIRECTS: usize = 20;

/// The statuses whose `Location` a request follows (RFC 9110 §15.4).
const REDIRECT_STATUSES: [u16; 5] = [301, 302, 303, 307, 308];

/// Dropped on a redirect to another origin, so credentials meant for one server
/// never reach another.
const CREDENTIAL_HEADERS: [&str; 3] = ["authorization", "cookie", "proxy-authorization"];

/// Dropped with the body when a redirect turns a request into a GET.
const BODY_HEADERS: [&str; 4] = [
    "content-encoding",
    "content-language",
    "content-location",
    "content-type",
];

/// What a request sends after its head.
#[derive(Clone)]
enum Payload {
    Empty,
    Text(String),
    Raw(Vec<u8>),
}

/// One request of a fetch: the first, or one a redirect asked for.
struct Hop {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    payload: Payload,
}

impl Hop {
    fn new(method: &str, url: &str, headers: Vec<(String, String)>, payload: Payload) -> Hop {
        Hop {
            method: method.to_string(),
            url: url.to_string(),
            headers,
            payload,
        }
    }

    /// The request a redirect from this one with `status` to `next` makes, as
    /// the Fetch standard does it: a 303, or a 301 or 302 answering a POST,
    /// becomes a GET without its body; a 307 or 308 repeats the method and body.
    fn redirected(mut self, status: u16, next: String, same_origin: bool) -> Hop {
        let to_get = match status {
            303 => !matches!(self.method.as_str(), "GET" | "HEAD"),
            301 | 302 => self.method == "POST",
            _ => false,
        };
        if to_get {
            self.method = "GET".to_string();
            self.payload = Payload::Empty;
            self.headers
                .retain(|(name, _)| !BODY_HEADERS.contains(&name.to_ascii_lowercase().as_str()));
        }
        if !same_origin {
            self.headers.retain(|(name, _)| {
                !CREDENTIAL_HEADERS.contains(&name.to_ascii_lowercase().as_str())
            });
        }
        self.url = next;
        self
    }
}

/// Sends each request of a fetch, following redirects, and reads the final
/// reply. A non-2xx status is a normal result. A malformed URL is a
/// `ValueError` and every other failure an `IOError`, in plain words, never the
/// HTTP client's own wording, naming the URL that failed.
fn fetch(mut hop: Hop, limits: &Limits) -> DogeResult {
    let first = hop.url.clone();
    let deadline = deadline_after(limits.timeout);
    for _ in 0..=MAX_REDIRECTS {
        let shown = if hop.url == first {
            first.clone()
        } else {
            format!("{} (redirected from {first})", hop.url)
        };
        let left = deadline.map_or(limits.timeout, |at| {
            at.saturating_duration_since(Instant::now())
        });
        if left.is_zero() {
            let timed_out = io::Error::from(io::ErrorKind::TimedOut);
            return Err(DogeError::io_error(format!(
                "cannot fetch {shown}: {}",
                connection_problem(&timed_out, limits)
            )));
        }
        let mut request = new_request(&hop.method, &hop.url, left)?;
        for (name, value) in &hop.headers {
            request = request.set(name, value);
        }
        let base = request.request_url().ok();
        let reply = send(request, hop.payload.clone(), &shown, limits)?;
        let location = reply
            .headers
            .iter()
            .find(|(name, _)| name == "location")
            .and_then(|(_, values)| values.first());
        let (Some(location), Some(base), true) =
            (location, base, REDIRECT_STATUSES.contains(&reply.status))
        else {
            return response_dict(&shown, reply, limits);
        };
        let from = base.as_url();
        let next = from.join(location).map_err(|_| {
            DogeError::io_error(format!(
                "cannot fetch {shown}: the server redirected to {}, which is not a valid URL",
                Quoted(location)
            ))
        })?;
        if !matches!(next.scheme(), "http" | "https") {
            return Err(DogeError::io_error(format!(
                "cannot fetch {shown}: the server redirected to {next}, and howl speaks only http:// and https://"
            )));
        }
        let same_origin = next.origin() == from.origin();
        hop = hop.redirected(reply.status, next.to_string(), same_origin);
    }
    Err(DogeError::io_error(format!(
        "cannot fetch {first}: the server redirected more than {MAX_REDIRECTS} times"
    )))
}

/// Sends `request` and reads its reply on a thread of its own, so an interrupt
/// stops the wait at once; the thread finishes within the request's timeout.
fn send(
    request: ureq::Request,
    payload: Payload,
    shown: &str,
    limits: &Limits,
) -> DogeResult<Reply> {
    let max_bytes = limits.max_bytes;
    match off_thread(move || exchange(request, payload, max_bytes))? {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(transport)) => Err(transport_error(shown, &transport, limits)),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot fetch {shown}: {}",
            os_problem(&err)
        ))),
    }
}

fn exchange(
    request: ureq::Request,
    payload: Payload,
    max_bytes: usize,
) -> Result<Reply, Box<ureq::Transport>> {
    let sent = match payload {
        Payload::Empty => request.call(),
        Payload::Text(text) => request.send_string(&text),
        Payload::Raw(bytes) => request.send_bytes(&bytes),
    };
    let response = match sent {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response,
        Err(ureq::Error::Transport(transport)) => return Err(Box::new(transport)),
    };
    let status = response.status();
    let mut headers: Vec<(String, Vec<String>)> = Vec::new();
    for name in response.headers_names() {
        if headers.iter().all(|(seen, _)| *seen != name) {
            let values = response
                .all(&name)
                .into_iter()
                .map(str::to_string)
                .collect();
            headers.push((name, values));
        }
    }
    let mut body = Vec::new();
    let read = response
        .into_reader()
        .take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut body);
    Ok(Reply {
        status,
        headers,
        body: read.map(|_| body),
    })
}

fn transport_error(url: &str, transport: &ureq::Transport, limits: &Limits) -> DogeError {
    let source = std::error::Error::source(transport);
    let io_source = source.and_then(|e| e.downcast_ref::<io::Error>());
    let problem = match transport.kind() {
        ErrorKind::InvalidUrl if !url.contains("://") => {
            return DogeError::value_error(format!(
                "{} is not a full URL: it needs a scheme and host, like https://example.com",
                Quoted(url)
            ));
        }
        ErrorKind::InvalidUrl => match source {
            Some(reason) => format!("the URL is not valid ({reason})"),
            None => "the URL is not valid".to_string(),
        },
        ErrorKind::UnknownScheme => "howl speaks only http:// and https://".to_string(),
        ErrorKind::Dns => super::HOST_NOT_FOUND.to_string(),
        ErrorKind::ConnectionFailed => match io_source {
            Some(err) => format!("could not connect: {}", connection_problem(err, limits)),
            None => "could not connect".to_string(),
        },
        ErrorKind::ProxyConnect => "could not connect through the proxy".to_string(),
        ErrorKind::ProxyUnauthorized => "the proxy refused its credentials".to_string(),
        ErrorKind::InvalidProxyUrl => "the proxy setting is not a valid URL".to_string(),
        ErrorKind::TooManyRedirects => "the server redirected too many times".to_string(),
        ErrorKind::BadStatus | ErrorKind::BadHeader => {
            "the server's reply is not valid HTTP".to_string()
        }
        ErrorKind::Io => match io_source {
            Some(err) => connection_problem(err, limits),
            None => "the connection failed".to_string(),
        },
        _ => "the request failed".to_string(),
    };
    let message = format!("cannot fetch {url}: {problem}");
    match transport.kind() {
        ErrorKind::InvalidUrl | ErrorKind::UnknownScheme | ErrorKind::InvalidProxyUrl => {
            DogeError::value_error(message)
        }
        _ => DogeError::io_error(message),
    }
}

/// The operating system's own words when it gave the error; otherwise a fixed
/// phrase, because other errors (TLS among them) can carry Rust type names.
fn connection_problem(err: &io::Error, limits: &Limits) -> String {
    if err.raw_os_error().is_some() {
        return os_problem(err);
    }
    match err.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            let unit = if limits.timeout == Duration::from_secs(1) {
                "second"
            } else {
                "seconds"
            };
            format!(
                "the server did not answer within {} {unit}",
                limits.timeout_shown
            )
        }
        io::ErrorKind::InvalidData => "the secure (TLS) connection could not be set up".to_string(),
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::BrokenPipe => "the connection was cut off".to_string(),
        _ => "the connection failed".to_string(),
    }
}

/// Header names are lowercased so a script reads them case-insensitively, and a
/// repeated header is joined with `", "` (RFC 9110 §5.3), except `set-cookie`,
/// always a List. The body is text (invalid UTF-8 becoming U+FFFD) or, with
/// `bytes`, Bytes; one past `max_bytes` is an `IOError`.
fn response_dict(url: &str, reply: Reply, limits: &Limits) -> DogeResult {
    let mut headers = OrderedMap::new();
    for (name, values) in reply.headers {
        let value = if name == SET_COOKIE {
            Value::list(values.into_iter().map(Value::str).collect())
        } else {
            Value::str(values.join(", "))
        };
        headers.insert(name, value);
    }
    let unreadable = |problem: String| {
        DogeError::io_error(format!("cannot read the response from {url}: {problem}"))
    };
    let body = reply
        .body
        .map_err(|err| unreadable(connection_problem(&err, limits)))?;
    if body.len() > limits.max_bytes {
        return Err(unreadable(body_too_large(limits.max_bytes))
            .with_hint("raise the limit with {\"max_bytes\": n} in howl.request"));
    }
    let body = if limits.bytes {
        Value::bytes(body)
    } else {
        Value::str(String::from_utf8_lossy(&body))
    };
    let mut entries = OrderedMap::new();
    entries.insert("status".to_string(), Value::int(i64::from(reply.status)));
    entries.insert("body".to_string(), body);
    entries.insert("headers".to_string(), Value::dict(headers));
    Ok(Value::dict(entries))
}

fn body_too_large(max_bytes: usize) -> String {
    const MIB: usize = 1024 * 1024;
    let size = if max_bytes % MIB == 0 {
        format!("{} MiB", max_bytes / MIB)
    } else {
        format!("{max_bytes} bytes")
    };
    format!("the body is larger than {size}, the most howl reads")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxied_request_goes_to_the_proxy_in_absolute_form() {
        use std::io::Write;
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = proxy.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = proxy.accept().unwrap();
            let mut head = Vec::new();
            let mut buf = [0u8; 512];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                head.extend_from_slice(&buf[..n]);
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\nproxied")
                .unwrap();
            String::from_utf8_lossy(&head).into_owned()
        });
        let url = "http://example.invalid/much";
        let limits = Limits::default();
        let request = agent(Some(&format!("http://127.0.0.1:{port}")))
            .unwrap()
            .request("GET", url)
            .timeout(limits.timeout);
        let result = send(request, Payload::Empty, url, &limits)
            .and_then(|reply| response_dict(url, reply, &limits))
            .unwrap();
        let head = server.join().unwrap();
        assert!(
            head.starts_with("GET http://example.invalid/much HTTP/1.1\r\n"),
            "{head}"
        );
        let Value::Dict(entries) = result else {
            panic!("expected a Dict")
        };
        assert_eq!(
            entries.borrow().get_str("body").unwrap().to_string(),
            "proxied"
        );
    }

    #[test]
    fn headers_are_checked_against_rfc_9110() {
        assert!(check_header("X-Request-Id", "abc 123\tdef").is_ok());
        let bad_name = check_header("bad name", "x").unwrap_err();
        assert_eq!(
            bad_name.message,
            "howl.request header \"bad name\" is not a valid header name"
        );
        assert_eq!(bad_name.hint(), Some(HEADER_NAME_HINT));
        assert!(check_header("", "x").is_err());
        assert!(check_header("X:Y", "x").is_err());
        let injected = check_header("X-A", "a\r\nInjected: 1").unwrap_err();
        assert_eq!(
            injected.message,
            "howl.request header \"X-A\" has a value holding a line break or NUL, which would end the header early and let the rest pose as another header"
        );
        assert_eq!(injected.hint(), Some("remove it"));
        assert!(check_header("X-A", "a\0").is_err());
        assert!(check_header("X-A", "\u{7}")
            .unwrap_err()
            .message
            .ends_with("a control character"));
        assert!(check_header("X-A", "café")
            .unwrap_err()
            .message
            .contains("outside ASCII"));
    }

    #[test]
    fn the_body_cap_reads_in_the_unit_it_was_set() {
        assert!(body_too_large(MAX_BODY_BYTES).starts_with("the body is larger than 10 MiB"));
        assert!(body_too_large(100).starts_with("the body is larger than 100 bytes"));
    }
}
