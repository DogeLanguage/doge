use std::cell::RefCell;
use std::io::{self, Read};
use std::net::IpAddr;
use std::rc::Rc;
use std::time::Duration;

use ureq::ErrorKind;

use crate::args::{byte_count, needs, seconds_arg, str_arg};
use crate::display::brief;
use crate::error::{os_problem, DogeError, DogeResult};
use crate::ordered_map::OrderedMap;
use crate::value::Value;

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

const HEADER_NAME_HINT: &str =
    "a header name is letters, digits, and !#$%&'*+-.^_`|~, with no spaces or colons";

const PROXY_HINT: &str = "set it like http://proxy.example:8080";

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
    let request = new_request("GET", url, &limits)?;
    request_result(url, request.call(), &limits)
}

/// Sends `body` as `text/plain; charset=utf-8`. Same return shape and error rule
/// as [`howl_get`].
pub fn howl_post(url: &Value, body: &Value) -> DogeResult {
    let url = str_arg("howl.post", url)?;
    let body = str_arg("howl.post", body)?;
    let limits = Limits::default();
    let request =
        new_request("POST", url, &limits)?.set("Content-Type", "text/plain; charset=utf-8");
    request_result(url, request.send_string(body), &limits)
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
            "unknown HTTP method {method:?}, expected one of {}",
            HTTP_METHODS.join(", ")
        )));
    }
    let url = str_arg("howl.request", url)?;

    let mut limits = Limits::default();
    let mut headers = Vec::new();
    let mut body: Option<Value> = None;
    if let Some(opts) = opts_dict(opts)? {
        for (key, value) in opts.borrow().iter() {
            match key.as_str() {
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
                other => {
                    return Err(DogeError::value_error(format!(
                        "howl.request got an unknown option {other:?}, expected {OPTION_KEYS}"
                    )));
                }
            }
        }
    }

    let mut request = new_request(&method, url, &limits)?;
    for (name, value) in &headers {
        request = request.set(name, value);
    }
    let sent = match &body {
        None | Some(Value::None) => request.call(),
        Some(Value::Str(text)) => request.send_string(text),
        Some(Value::Bytes(bytes)) => request.send_bytes(bytes),
        Some(other) => return Err(needs("howl.request body", "a Str or Bytes", other)),
    };
    request_result(url, sent, &limits)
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
    for (name, header) in entries.iter() {
        let Value::Str(header) = header else {
            return Err(needs(
                format_args!("howl.request header {name:?}"),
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
            "howl.request header {name:?} is not a valid header name"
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
            "howl.request header {name:?} has a value holding {problem}"
        ))
        .with_hint(fix)),
        None => Ok(()),
    }
}

/// Validates the URL scheme and the proxy before ureq sees them.
fn new_request(method: &str, url: &str, limits: &Limits) -> DogeResult<ureq::Request> {
    let proxy = proxy_for(url, &|name| std::env::var(name).ok())?;
    Ok(agent(proxy.as_deref())?
        .request(method, url)
        .timeout(limits.timeout))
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
    let mut builder = ureq::AgentBuilder::new().try_proxy_from_env(false);
    if let Some(proxy) = proxy {
        let parsed = ureq::Proxy::new(proxy).map_err(|_| {
            DogeError::value_error(format!(
                "howl cannot use the proxy {proxy:?} from the environment"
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

/// The proxy `url` goes through, from `HTTPS_PROXY` or `HTTP_PROXY` by its
/// scheme, unless `NO_PROXY` exempts its host; lower-case names win, as in curl
/// and Python. Loopback is never proxied. `HTTP_PROXY` in upper case is ignored
/// when `REQUEST_METHOD` is set: in a CGI script any client can set it (httpoxy).
fn proxy_for(url: &str, env: &dyn Fn(&str) -> Option<String>) -> DogeResult<Option<String>> {
    let Some((scheme, rest)) = url.split_once("://") else {
        return Ok(None);
    };
    let cgi = env("REQUEST_METHOD").is_some();
    let names: &[&str] = match scheme.to_ascii_lowercase().as_str() {
        "https" => &["https_proxy", "HTTPS_PROXY"],
        "http" if cgi => &["http_proxy"],
        "http" => &["http_proxy", "HTTP_PROXY"],
        _ => return Ok(None),
    };
    let Some(proxy) = names
        .iter()
        .find_map(|name| env(name).filter(|value| !value.is_empty()))
    else {
        return Ok(None);
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let (host, port) = split_host_port(host_port);
    let default_port = if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        80
    };
    let port = port.unwrap_or(default_port);
    let no_proxy = env("no_proxy")
        .or_else(|| env("NO_PROXY"))
        .unwrap_or_default();
    if is_loopback(&host) || bypasses(&no_proxy, &host, port) {
        return Ok(None);
    }
    let scheme_end = proxy.find("://");
    if let Some(end) = scheme_end.filter(|&end| !proxy[..end].eq_ignore_ascii_case("http")) {
        return Err(DogeError::value_error(format!(
            "howl can use only an http:// proxy, but the environment names {:?}",
            &proxy[..end + 3]
        ))
        .with_hint(PROXY_HINT));
    }
    Ok(Some(proxy))
}

/// `host` lower-cased and without IPv6 brackets, and the port if one is given.
fn split_host_port(host_port: &str) -> (String, Option<u16>) {
    let (host, port) = match host_port.strip_prefix('[') {
        Some(v6) => match v6.split_once(']') {
            Some((host, rest)) => (host, rest.strip_prefix(':')),
            None => (v6, None),
        },
        None => match host_port.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (host, Some(port)),
            _ => (host_port, None),
        },
    };
    (
        host.trim_end_matches('.').to_ascii_lowercase(),
        port.and_then(|port| port.parse().ok()),
    )
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Whether one comma-separated `NO_PROXY` entry covers `host:port`: `*` covers
/// every host, `example.com` the domain and its subdomains, `.example.com` the
/// subdomains only, an IP itself, `10.0.0.0/8` its block, and a `:port` suffix
/// narrows any of them to that port.
fn bypasses(no_proxy: &str, host: &str, port: u16) -> bool {
    no_proxy.split(',').map(str::trim).any(|entry| {
        if entry == "*" {
            return true;
        }
        let (pattern, entry_port) = if entry.contains('/') {
            (entry.to_ascii_lowercase(), None)
        } else {
            split_host_port(entry)
        };
        if pattern.is_empty() || entry_port.is_some_and(|wanted| wanted != port) {
            return false;
        }
        if let Some((net, bits)) = pattern.split_once('/') {
            return in_block(host, net, bits);
        }
        match pattern.strip_prefix('.') {
            Some(domain) => host.ends_with(&format!(".{domain}")),
            None => host == pattern || host.ends_with(&format!(".{pattern}")),
        }
    })
}

fn in_block(host: &str, net: &str, bits: &str) -> bool {
    let (Ok(host), Ok(net), Ok(bits)) = (
        host.parse::<IpAddr>(),
        net.parse::<IpAddr>(),
        bits.parse::<u32>(),
    ) else {
        return false;
    };
    let wide = |ip: IpAddr| -> (u128, u32) {
        match ip {
            IpAddr::V4(v4) => (u128::from(u32::from(v4)) << 96, 32),
            IpAddr::V6(v6) => (u128::from(v6), 128),
        }
    };
    let ((host, width), (net, net_width)) = (wide(host), wide(net));
    if width != net_width || bits > width {
        return false;
    }
    let mask = u128::MAX.checked_shl(128 - bits).unwrap_or(0);
    host & mask == net & mask
}

/// A non-2xx status (`Error::Status`) is a normal result. A malformed URL is a
/// `ValueError` and every other failure an `IOError`, in plain words, never the
/// HTTP client's own wording.
fn request_result(
    url: &str,
    result: Result<ureq::Response, ureq::Error>,
    limits: &Limits,
) -> DogeResult {
    match result {
        Ok(response) | Err(ureq::Error::Status(_, response)) => {
            response_dict(url, response, limits)
        }
        Err(ureq::Error::Transport(transport)) => Err(transport_error(url, &transport, limits)),
    }
}

fn transport_error(url: &str, transport: &ureq::Transport, limits: &Limits) -> DogeError {
    let source = std::error::Error::source(transport);
    let io_source = source.and_then(|e| e.downcast_ref::<io::Error>());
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
fn response_dict(url: &str, response: ureq::Response, limits: &Limits) -> DogeResult {
    let status = response.status() as i64;
    let mut headers = OrderedMap::new();
    for name in response.headers_names() {
        if headers.get(&name).is_some() {
            continue;
        }
        let values = response.all(&name);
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
    let mut body = Vec::new();
    response
        .into_reader()
        .take(limits.max_bytes as u64 + 1)
        .read_to_end(&mut body)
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
    entries.insert("status".to_string(), Value::int(status));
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

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    fn proxy(url: &str, pairs: &[(&str, &str)]) -> Option<String> {
        proxy_for(url, &env_of(pairs)).unwrap()
    }

    #[test]
    fn the_scheme_picks_the_proxy_variable() {
        let env = [
            ("HTTPS_PROXY", "http://secure:1"),
            ("HTTP_PROXY", "http://plain:2"),
        ];
        assert_eq!(
            proxy("https://example.com/", &env).as_deref(),
            Some("http://secure:1")
        );
        assert_eq!(
            proxy("http://example.com/", &env).as_deref(),
            Some("http://plain:2")
        );
        assert_eq!(proxy("http://example.com/", &[]), None);
        let both = [
            ("http_proxy", "http://lower:1"),
            ("HTTP_PROXY", "http://upper:2"),
        ];
        assert_eq!(
            proxy("http://example.com", &both).as_deref(),
            Some("http://lower:1")
        );
    }

    #[test]
    fn cgi_ignores_an_upper_case_http_proxy() {
        let env = [("HTTP_PROXY", "http://evil:1"), ("REQUEST_METHOD", "GET")];
        assert_eq!(proxy("http://example.com/", &env), None);
        let env = [("http_proxy", "http://ok:1"), ("REQUEST_METHOD", "GET")];
        assert_eq!(
            proxy("http://example.com/", &env).as_deref(),
            Some("http://ok:1")
        );
    }

    #[test]
    fn no_proxy_and_loopback_go_direct() {
        let with = |no_proxy: &'static str| [("HTTPS_PROXY", "http://p:1"), ("NO_PROXY", no_proxy)];
        let direct = |url: &str, no_proxy: &'static str| proxy(url, &with(no_proxy)).is_none();
        assert!(direct("https://example.com/", "*"));
        assert!(direct("https://example.com/", "example.com"));
        assert!(direct("https://api.Example.com/x", "example.com"));
        assert!(!direct("https://example.com/", ".example.com"));
        assert!(direct("https://a.example.com/", ".example.com"));
        assert!(!direct("https://notexample.com/", "example.com"));
        assert!(direct("https://example.com/", "other.org, example.com"));
        assert!(direct("https://10.1.2.3/", "10.0.0.0/8"));
        assert!(!direct("https://11.1.2.3/", "10.0.0.0/8"));
        assert!(direct("https://[fd00::1]:8443/", "fd00::/8"));
        assert!(direct("https://example.com:8443/", "example.com:8443"));
        assert!(!direct("https://example.com/", "example.com:8443"));
        assert!(direct("https://user@example.com/", "example.com"));
        for loopback in [
            "http://localhost:1/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "http://a.localhost/",
        ] {
            assert!(direct(loopback, ""), "{loopback}");
        }
    }

    #[test]
    fn only_an_http_proxy_is_usable() {
        let env = [("HTTPS_PROXY", "socks5://p:1")];
        let err = proxy_for("https://example.com/", &env_of(&env)).unwrap_err();
        assert_eq!(
            err.message,
            "howl can use only an http:// proxy, but the environment names \"socks5://\""
        );
        assert_eq!(err.hint(), Some(PROXY_HINT));
        assert_eq!(
            proxy(
                "https://example.com/",
                &[("HTTPS_PROXY", "proxy.local:3128")]
            )
            .as_deref(),
            Some("proxy.local:3128")
        );
    }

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
        let result = request_result(url, request.call(), &limits).unwrap();
        let head = server.join().unwrap();
        assert!(
            head.starts_with("GET http://example.invalid/much HTTP/1.1\r\n"),
            "{head}"
        );
        let Value::Dict(entries) = result else {
            panic!("expected a Dict")
        };
        assert_eq!(entries.borrow().get("body").unwrap().to_string(), "proxied");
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
