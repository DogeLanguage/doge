use std::cell::RefCell;
use std::io::{self, Read};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ureq::tls::TlsConfig;
use ureq::{http, Agent, AsSendBody, Body};
use url::Url;

use crate::args::{byte_count, needs, seconds_arg, str_arg};
use crate::display::{brief, Quoted};
use crate::error::{os_problem, DogeError, DogeResult};
use crate::interrupt::{deadline_after, off_thread};
use crate::ordered_map::OrderedMap;
use crate::value::Value;

use super::failure::{body_too_large, connection_problem, failure, problem};
use super::proxy::{proxy_for, PROXY_HINT};
use super::redirect::{Hop, MAX_REDIRECTS};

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
pub(super) struct Limits {
    pub(super) timeout: Duration,
    /// The timeout as the script wrote it, for messages.
    pub(super) timeout_shown: String,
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

/// The URL a request goes to, checked before ureq sees it: a full http:// or
/// https:// URL, else a `ValueError` in plain words. `shown` names it in one.
fn checked_url(url: &str, shown: &str) -> DogeResult<Url> {
    let full = url.contains("://");
    let not_full = || {
        DogeError::value_error(format!(
            "{} is not a full URL: it needs a scheme and host, like https://example.com",
            Quoted(url)
        ))
    };
    let parsed = match Url::parse(url) {
        Ok(parsed) => parsed,
        Err(_) if !full => return Err(not_full()),
        Err(reason) => {
            return Err(DogeError::value_error(format!(
                "cannot fetch {shown}: the URL is not valid ({reason})"
            )))
        }
    };
    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        _ if !full => Err(not_full()),
        _ => Err(DogeError::value_error(format!(
            "cannot fetch {shown}: howl speaks only http:// and https://"
        ))),
    }
}

/// The head of `hop`'s request to `url`, its payload riding along until the
/// thread that sends it.
fn new_request(hop: &Hop, url: &Url, shown: &str) -> DogeResult<http::Request<Payload>> {
    let mut request = http::Request::builder()
        .method(hop.method.as_str())
        .uri(url.as_str());
    for (name, value) in &hop.headers {
        request = request.header(name, value);
    }
    request
        .body(hop.payload.clone())
        .map_err(|_| DogeError::value_error(format!("cannot fetch {shown}: the URL is not valid")))
}

thread_local! {
    /// One agent per proxy setting, kept for the thread's life so connections
    /// are reused across requests (keep-alive).
    static AGENTS: RefCell<Vec<(Option<String>, Agent)>> = const { RefCell::new(Vec::new()) };
}

/// Redirects are followed by [`Hop::follow`], so the agent follows none, and a
/// non-2xx status is a reply like any other.
fn agent(proxy: Option<&str>) -> DogeResult<Agent> {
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
    let parsed = proxy
        .map(|proxy| {
            ureq::Proxy::new(proxy).map_err(|_| {
                DogeError::value_error(format!(
                    "howl cannot use the proxy {} from the environment",
                    Quoted(proxy)
                ))
                .with_hint(PROXY_HINT)
            })
        })
        .transpose()?;
    let tls = TlsConfig::builder()
        .unversioned_rustls_crypto_provider(ring_provider())
        .build();
    let config = Agent::config_builder()
        .proxy(parsed)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .tls_config(tls)
        .build();
    let agent = Agent::new_with_config(config);
    AGENTS.with(|agents| {
        agents
            .borrow_mut()
            .push((proxy.map(str::to_string), agent.clone()))
    });
    Ok(agent)
}

/// rustls's pure-Rust `ring` crypto, as howl has always used. rustls deprecates
/// it for lacking post-quantum key exchange, but its alternative, aws-lc-rs, is a
/// C library built with cmake, which every script importing `howl` would need.
#[expect(
    deprecated,
    reason = "ring keeps the howl build pure Rust; aws-lc-rs needs a C toolchain and cmake"
)]
fn ring_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// A response read whole on the thread that sent its request. Header names
/// are lowercase, each with every value it was sent with.
struct Reply {
    status: u16,
    headers: Vec<(String, Vec<String>)>,
    /// At most one byte past the cap, so a body over it shows.
    body: Result<Vec<u8>, ureq::Error>,
}

/// What a request sends after its head.
#[derive(Clone)]
pub(super) enum Payload {
    Empty,
    Text(String),
    Raw(Vec<u8>),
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
        let url = checked_url(&hop.url, &shown)?;
        let proxy = proxy_for(&hop.url, &|name| std::env::var(name).ok())?;
        let agent = agent(proxy.as_deref())?;
        let request = new_request(&hop, &url, &shown)?;
        let reply = send(agent, request, left, &shown, limits)?;
        let location = reply
            .headers
            .iter()
            .find(|(name, _)| name == "location")
            .and_then(|(_, values)| values.first());
        match hop.follow(reply.status, location.map(String::as_str), &url, &shown)? {
            Some(next) => hop = next,
            None => return response_dict(&shown, reply, limits),
        }
    }
    Err(DogeError::io_error(format!(
        "cannot fetch {first}: the server redirected more than {MAX_REDIRECTS} times"
    )))
}

/// Sends `request` and reads its reply on a thread of its own, so an interrupt
/// stops the wait at once; the thread finishes within `timeout`.
fn send(
    agent: Agent,
    request: http::Request<Payload>,
    timeout: Duration,
    shown: &str,
    limits: &Limits,
) -> DogeResult<Reply> {
    let max_bytes = limits.max_bytes;
    match off_thread(move || exchange(&agent, request, timeout, max_bytes))? {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(err)) => Err(failure(shown, &err, limits)),
        Err(err) => Err(DogeError::io_error(format!(
            "cannot fetch {shown}: {}",
            os_problem(&err)
        ))),
    }
}

fn exchange(
    agent: &Agent,
    request: http::Request<Payload>,
    timeout: Duration,
    max_bytes: usize,
) -> Result<Reply, ureq::Error> {
    let (head, payload) = request.into_parts();
    let response = match payload {
        Payload::Empty => run(agent, head, (), timeout),
        Payload::Text(text) => run(agent, head, text, timeout),
        Payload::Raw(bytes) => run(agent, head, bytes, timeout),
    }?;
    let (head, body) = response.into_parts();
    let headers = head
        .headers
        .keys()
        .map(|name| {
            let values = head.headers.get_all(name);
            let values = values.iter().map(|value| header_text(value.as_bytes()));
            (name.as_str().to_string(), values.collect())
        })
        .collect();
    let mut bytes = Vec::new();
    let read = body
        .into_reader()
        .take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes);
    Ok(Reply {
        status: head.status.as_u16(),
        headers,
        body: read.map(|_| bytes).map_err(ureq::Error::from),
    })
}

fn run<S: AsSendBody>(
    agent: &Agent,
    head: http::request::Parts,
    body: S,
    timeout: Duration,
) -> Result<http::Response<Body>, ureq::Error> {
    let request = agent
        .configure_request(http::Request::from_parts(head, body))
        .timeout_global(Some(timeout))
        .build();
    agent.run(request)
}

/// A header value as text: UTF-8 when it is, else Latin-1, the encoding RFC
/// 9110 §5.5 leaves for bytes outside ASCII, so no byte is lost.
fn header_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().copied().map(char::from).collect(),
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
        .map_err(|err| unreadable(problem(&err, limits)))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads one request head from `stream`.
    fn head_from(stream: &mut std::net::TcpStream) -> String {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            assert_eq!(stream.read(&mut byte).unwrap(), 1, "the client hung up");
            head.push(byte[0]);
        }
        String::from_utf8_lossy(&head).into_owned()
    }

    #[test]
    fn a_proxied_request_tunnels_through_the_proxy() {
        use std::io::Write;
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = proxy.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = proxy.accept().unwrap();
            let connect = head_from(&mut stream);
            stream
                .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                .unwrap();
            let tunneled = head_from(&mut stream);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\nproxied")
                .unwrap();
            (connect, tunneled)
        });
        let url = "http://example.invalid/much";
        let limits = Limits::default();
        let agent = agent(Some(&format!("http://127.0.0.1:{port}"))).unwrap();
        let hop = Hop::new("GET", url, Vec::new(), Payload::Empty);
        let request = new_request(&hop, &checked_url(url, url).unwrap(), url).unwrap();
        let result = send(agent, request, limits.timeout, url, &limits)
            .and_then(|reply| response_dict(url, reply, &limits))
            .unwrap();
        let (connect, tunneled) = server.join().unwrap();
        assert!(
            connect.starts_with("CONNECT example.invalid:80 HTTP/1.1\r\n"),
            "{connect}"
        );
        assert!(tunneled.starts_with("GET /much HTTP/1.1\r\n"), "{tunneled}");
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
