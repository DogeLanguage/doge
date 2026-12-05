use std::io::{Read, Write};
use std::thread;

use super::*;
use crate::stdlib::howl::redirect::MAX_REDIRECTS;

#[test]
fn http_get_returns_status_and_body() {
    // A loopback server, so the test never touches the network.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = "much not found";
            let response = format!(
                "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });

    let url = Value::str(format!("http://127.0.0.1:{port}/"));
    let result = howl_get(&url).unwrap();
    handle.join().unwrap();

    match result {
        Value::Dict(entries) => {
            let entries = entries.borrow();
            assert!(entries
                .get_str("status")
                .is_some_and(|v| crate::values_equal(v, &Value::int(404))));
            assert!(
                matches!(entries.get_str("body"), Some(Value::Str(s)) if &**s == "much not found")
            );
        }
        other => panic!("expected a Dict, got {}", other.type_name()),
    }
}

#[test]
fn http_get_on_a_dead_port_is_a_catchable_io_error() {
    let port = DEAD_PORT;
    let err = howl_get(&Value::str(format!("http://127.0.0.1:{port}/"))).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
}

/// Captures the whole request, including any `Content-Length` body, and replies
/// `200 OK` with a JSON content type.
fn capture_server() -> (u16, thread::JoinHandle<String>) {
    let (port, handle) = serving(vec![reply(
        "200 OK",
        "Content-Type: application/json\r\n",
        "wow ok",
    )]);
    let handle = thread::spawn(move || handle.join().unwrap().remove(0));
    (port, handle)
}

/// A whole response that closes its connection.
fn reply(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Answers one request per connection with each response in turn, and gives
/// back every request it read, body included.
fn serving(responses: Vec<String>) -> (u16, thread::JoinHandle<Vec<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let mut requests = Vec::new();
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            requests.push(read_request(&mut stream));
            let _ = stream.write_all(response.as_bytes());
        }
        requests
    });
    (port, handle)
}

fn read_request(stream: &mut std::net::TcpStream) -> String {
    let mut request = Vec::new();
    let mut buf = [0u8; 1024];
    loop {
        let n = stream.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        request.extend_from_slice(&buf[..n]);
        if let Some(head_end) = find_subslice(&request, b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&request[..head_end]).to_lowercase();
            let content_length = head
                .split("\r\n")
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if request.len() >= head_end + 4 + content_length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&request).into_owned()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn dict_of(pairs: &[(&str, Value)]) -> Value {
    let mut entries = OrderedMap::new();
    for (key, value) in pairs {
        entries.insert((*key).to_string(), value.clone());
    }
    Value::dict(entries)
}

#[test]
fn http_request_sends_method_headers_and_body() {
    let (port, handle) = capture_server();
    let url = Value::str(format!("http://127.0.0.1:{port}/invoices"));
    let opts = dict_of(&[
        (
            "headers",
            dict_of(&[
                ("Authorization", Value::str("Bearer secret")),
                ("Content-Type", Value::str("application/json")),
            ]),
        ),
        ("body", Value::str("{\"much\":\"json\"}")),
    ]);
    let result = howl_request(&Value::str("post"), &url, &opts).unwrap();
    let request = handle.join().unwrap();

    assert!(request.starts_with("POST /invoices HTTP/1.1\r\n"));
    assert_eq!(header_of(&request, "authorization"), Some("Bearer secret"));
    assert_eq!(
        header_of(&request, "content-type"),
        Some("application/json")
    );
    assert!(request.ends_with("{\"much\":\"json\"}"));

    match result {
        Value::Dict(entries) => {
            let entries = entries.borrow();
            assert!(entries
                .get_str("status")
                .is_some_and(|v| crate::values_equal(v, &Value::int(200))));
            let headers = match entries.get_str("headers") {
                Some(Value::Dict(h)) => h.borrow(),
                other => panic!("expected a headers Dict, got {other:?}"),
            };
            assert!(matches!(
                headers.get_str("content-type"),
                Some(Value::Str(s)) if &**s == "application/json"
            ));
        }
        other => panic!("expected a Dict, got {}", other.type_name()),
    }
}

#[test]
fn http_request_sends_a_bytes_body_raw() {
    let (port, handle) = capture_server();
    let url = Value::str(format!("http://127.0.0.1:{port}/"));
    let opts = dict_of(&[("body", Value::bytes([0x50, 0x44, 0x46]))]);
    howl_request(&Value::str("PUT"), &url, &opts).unwrap();
    let request = handle.join().unwrap();
    assert!(request.starts_with("PUT / HTTP/1.1\r\n"));
    assert!(request.ends_with("PDF"));
}

#[test]
fn http_request_without_options_is_a_bare_request() {
    let (port, handle) = capture_server();
    let url = Value::str(format!("http://127.0.0.1:{port}/"));
    let result = howl_request(&Value::str("GET"), &url, &Value::None).unwrap();
    let request = handle.join().unwrap();
    assert!(request.starts_with("GET / HTTP/1.1\r\n"));
    assert!(matches!(result, Value::Dict(_)));
}

#[test]
fn http_request_rejects_an_unknown_method() {
    let err =
        howl_request(&Value::str("FETCH"), &Value::str("http://x/"), &Value::None).unwrap_err();
    assert_eq!(err.kind, ErrorKind::ValueError);
}

#[test]
fn http_request_rejects_an_unknown_option() {
    let opts = dict_of(&[("query", Value::str("nope"))]);
    let err = howl_request(&Value::str("GET"), &Value::str("http://x/"), &opts).unwrap_err();
    assert_eq!(err.kind, ErrorKind::ValueError);
}

#[test]
fn http_request_rejects_a_non_text_body() {
    let opts = dict_of(&[("body", Value::int(42))]);
    let err = howl_request(&Value::str("POST"), &Value::str("http://x/"), &opts).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeError);
}

#[test]
fn http_request_rejects_non_dict_options_and_headers() {
    let url = Value::str("http://x/");
    let err = howl_request(&Value::str("GET"), &url, &Value::int(1)).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeError);
    assert_eq!(
        err.message,
        "howl.request needs a Dict for its options, got an Int"
    );
    let opts = dict_of(&[("headers", Value::int(1))]);
    let err = howl_request(&Value::str("GET"), &url, &opts).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeError);
    assert_eq!(
        err.message,
        "howl.request needs a Dict for its headers, got an Int"
    );
}

#[test]
fn http_request_rejects_a_non_str_header_value() {
    let opts = dict_of(&[("headers", dict_of(&[("X-Count", Value::int(3))]))]);
    let err = howl_request(&Value::str("GET"), &Value::str("http://x/"), &opts).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeError);
}

#[test]
fn http_get_response_includes_headers() {
    let (port, handle) = capture_server();
    let result = howl_get(&Value::str(format!("http://127.0.0.1:{port}/"))).unwrap();
    handle.join().unwrap();
    match result {
        Value::Dict(entries) => {
            let entries = entries.borrow();
            let headers = match entries.get_str("headers") {
                Some(Value::Dict(h)) => h.borrow(),
                other => panic!("expected a headers Dict, got {other:?}"),
            };
            assert!(headers.get_str("content-type").is_some());
        }
        other => panic!("expected a Dict, got {}", other.type_name()),
    }
}

#[test]
fn a_bad_url_is_a_value_error_in_plain_words() {
    let full = "it needs a scheme and host, like https://example.com";
    let cases = [
        ("x", format!("\"x\" is not a full URL: {full}")),
        (
            "mailto:a@b.c",
            format!("\"mailto:a@b.c\" is not a full URL: {full}"),
        ),
        (
            "ftp://x",
            "cannot fetch ftp://x: howl speaks only http:// and https://".into(),
        ),
        (
            "http://",
            "cannot fetch http://: the URL is not valid (empty host)".into(),
        ),
        (
            "http://x:99999",
            "cannot fetch http://x:99999: the URL is not valid (invalid port number)".into(),
        ),
    ];
    for (url, message) in cases {
        let err = howl_get(&Value::str(url)).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError, "{url}");
        assert_eq!(err.message, message);
        let err = howl_request(&Value::str("GET"), &Value::str(url), &Value::None).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError, "{url}");
    }
    let port = DEAD_PORT;
    let url = format!("http://127.0.0.1:{port}/");
    let err = howl_get(&Value::str(url.as_str())).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert!(err
        .message
        .starts_with(&format!("cannot fetch {url}: could not connect: ")));
}

#[test]
fn a_response_body_past_the_cap_is_an_io_error() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0u8; 1024]);
        let body = vec![b'w'; 10 * 1024 * 1024 + 1];
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&body);
    });
    let url = format!("http://127.0.0.1:{port}/");
    let err = howl_get(&Value::str(url.as_str())).unwrap_err();
    handle.join().unwrap();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert_eq!(
        err.message,
        format!("cannot read the response from {url}: the body is larger than 10 MiB, the most howl reads")
    );
    assert_eq!(
        err.hint(),
        Some("raise the limit with {\"max_bytes\": n} in howl.request")
    );
}

/// Serves each canned response, in order, over one kept-alive connection, and
/// gives back the request heads it read.
fn scripted_server(responses: Vec<Vec<u8>>) -> (u16, thread::JoinHandle<Vec<String>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut heads = Vec::new();
        let mut pending = Vec::new();
        for response in responses {
            let mut buf = [0u8; 1024];
            let end = loop {
                if let Some(end) = find_subslice(&pending, b"\r\n\r\n") {
                    break end + 4;
                }
                let n = stream.read(&mut buf).unwrap();
                assert!(n > 0, "the client hung up before its request");
                pending.extend_from_slice(&buf[..n]);
            };
            heads.push(String::from_utf8_lossy(&pending[..end]).into_owned());
            pending.drain(..end);
            stream.write_all(&response).unwrap();
        }
        heads
    });
    (port, handle)
}

/// The body, and a reader for one response header as `bark` shows it.
fn response_parts(result: Value) -> (Value, impl Fn(&str) -> String) {
    let Value::Dict(entries) = result else {
        panic!("expected a Dict")
    };
    let entries = entries.borrow();
    let headers = entries.get_str("headers").cloned().unwrap_or(Value::None);
    let header = move |name: &str| match &headers {
        Value::Dict(map) => map
            .borrow()
            .get_str(name)
            .map(Value::to_string)
            .unwrap_or_default(),
        _ => panic!("expected a headers Dict"),
    };
    (
        entries.get_str("body").cloned().unwrap_or(Value::None),
        header,
    )
}

#[test]
fn repeated_headers_join_and_set_cookie_is_a_list() {
    let response = b"HTTP/1.1 200 OK\r\nX-Tag: a\r\nSet-Cookie: id=1; Path=/\r\nx-tag: b\r\nSet-Cookie: theme=dark, wide\r\nContent-Length: 0\r\n\r\n";
    let (port, handle) = scripted_server(vec![response.to_vec()]);
    let result = howl_get(&Value::str(format!("http://127.0.0.1:{port}/"))).unwrap();
    handle.join().unwrap();
    let (_, header) = response_parts(result);
    assert_eq!(header("x-tag"), "a, b");
    assert_eq!(
        header("set-cookie"),
        "[\"id=1; Path=/\", \"theme=dark, wide\"]"
    );
}

#[test]
fn a_bytes_body_arrives_unchanged_and_max_bytes_caps_it() {
    let binary = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n\xff\x00\x89".to_vec();
    let (port, handle) = scripted_server(vec![binary.clone(), binary]);
    let url = Value::str(format!("http://127.0.0.1:{port}/"));
    let raw = dict_of(&[("bytes", Value::Bool(true))]);
    let (body, _) = response_parts(howl_request(&Value::str("GET"), &url, &raw).unwrap());
    assert!(matches!(body, Value::Bytes(b) if b[..] == [0xff, 0x00, 0x89]));
    let capped = dict_of(&[("max_bytes", Value::int(2))]);
    let err = howl_request(&Value::str("GET"), &url, &capped).unwrap_err();
    handle.join().unwrap();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert!(
        err.message
            .ends_with("the body is larger than 2 bytes, the most howl reads"),
        "{}",
        err.message
    );
}

#[test]
fn requests_on_one_thread_reuse_the_connection() {
    let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec();
    let (port, handle) = scripted_server(vec![ok.clone(), ok]);
    let url = Value::str(format!("http://127.0.0.1:{port}/"));
    let quick = dict_of(&[("timeout", Value::int(5))]);
    for _ in 0..2 {
        let (body, _) = response_parts(howl_request(&Value::str("GET"), &url, &quick).unwrap());
        assert_eq!(body.to_string(), "ok");
    }
    assert_eq!(handle.join().unwrap().len(), 2);
}

#[test]
fn a_request_timeout_is_an_io_error_in_the_scripts_seconds() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let silent = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        thread::sleep(Duration::from_millis(600));
        drop(stream);
    });
    let url = format!("http://127.0.0.1:{port}/");
    let opts = dict_of(&[("timeout", Value::Float(0.2))]);
    let err = howl_request(&Value::str("GET"), &Value::str(url.as_str()), &opts).unwrap_err();
    silent.join().unwrap();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert!(
        err.message
            .ends_with("the server did not answer within 0.2 seconds"),
        "{}",
        err.message
    );
}

#[test]
fn a_bad_header_is_a_value_error_before_anything_is_sent() {
    let port = DEAD_PORT;
    let url = Value::str(format!("http://127.0.0.1:{port}/"));
    for headers in [
        dict_of(&[("X-A", Value::str("a\r\nInjected: 1"))]),
        dict_of(&[("bad name", Value::str("x"))]),
    ] {
        let opts = dict_of(&[("headers", headers)]);
        let err = howl_request(&Value::str("GET"), &url, &opts).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError, "{}", err.message);
    }
    let bad = dict_of(&[("timeout", Value::int(0))]);
    assert_eq!(
        howl_request(&Value::str("GET"), &url, &bad)
            .unwrap_err()
            .kind,
        ErrorKind::ValueError
    );
}

fn header_of<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request.split("\r\n").find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn status_and_body(result: &Value) -> (String, String) {
    let Value::Dict(entries) = result else {
        panic!("expected a Dict")
    };
    let entries = entries.borrow();
    let field = |key: &str| {
        entries
            .get_str(key)
            .map(Value::to_string)
            .unwrap_or_default()
    };
    (field("status"), field("body"))
}

#[test]
fn a_redirect_to_another_origin_turns_a_post_into_a_get_without_credentials() {
    let (there, landed) = serving(vec![reply("200 OK", "", "landed")]);
    let moved = format!("Location: http://127.0.0.1:{there}/there\r\n");
    let (here, asked) = serving(vec![reply("302 Found", &moved, "")]);
    let opts = dict_of(&[
        (
            "headers",
            dict_of(&[
                ("Authorization", Value::str("Bearer much-secret")),
                ("Cookie", Value::str("treat=1")),
                ("X-Kept", Value::str("wow")),
            ]),
        ),
        ("body", Value::str("much data")),
    ]);
    let url = Value::str(format!("http://127.0.0.1:{here}/"));
    let result = howl_request(&Value::str("POST"), &url, &opts).unwrap();
    assert_eq!(status_and_body(&result), ("200".into(), "landed".into()));
    let first = asked.join().unwrap().remove(0);
    assert!(first.starts_with("POST / HTTP/1.1\r\n"), "{first}");
    assert_eq!(
        header_of(&first, "authorization"),
        Some("Bearer much-secret")
    );
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        header_of(&first, "user-agent"),
        Some(format!("doge/{version}").as_str())
    );
    let second = landed.join().unwrap().remove(0);
    assert!(second.starts_with("GET /there HTTP/1.1\r\n"), "{second}");
    assert_eq!(header_of(&second, "authorization"), None);
    assert_eq!(header_of(&second, "cookie"), None);
    assert_eq!(header_of(&second, "content-type"), None);
    assert_eq!(header_of(&second, "x-kept"), Some("wow"));
    assert!(second.ends_with("\r\n\r\n"), "{second}");
}

#[test]
fn a_307_on_the_same_origin_repeats_the_method_body_and_credentials() {
    let (port, asked) = serving(vec![
        reply("307 Temporary Redirect", "Location: /again\r\n", ""),
        reply("201 Created", "", "made"),
    ]);
    let opts = dict_of(&[
        (
            "headers",
            dict_of(&[
                ("Authorization", Value::str("Bearer much-secret")),
                ("User-Agent", Value::str("shibe/1")),
            ]),
        ),
        ("body", Value::str("much data")),
    ]);
    let url = Value::str(format!("http://127.0.0.1:{port}/"));
    let result = howl_request(&Value::str("PUT"), &url, &opts).unwrap();
    assert_eq!(status_and_body(&result), ("201".into(), "made".into()));
    let again = asked.join().unwrap().remove(1);
    assert!(again.starts_with("PUT /again HTTP/1.1\r\n"), "{again}");
    assert!(again.ends_with("\r\n\r\nmuch data"), "{again}");
    assert_eq!(
        header_of(&again, "authorization"),
        Some("Bearer much-secret")
    );
    assert_eq!(header_of(&again, "user-agent"), Some("shibe/1"));
}

#[test]
fn a_redirect_without_a_location_or_with_another_status_comes_back_as_is() {
    let (port, asked) = serving(vec![
        reply("302 Found", "", "no map"),
        reply("304 Not Modified", "Location: /elsewhere\r\n", ""),
    ]);
    let url = Value::str(format!("http://127.0.0.1:{port}/"));
    let result = howl_get(&url).unwrap();
    assert_eq!(status_and_body(&result), ("302".into(), "no map".into()));
    let result = howl_get(&url).unwrap();
    assert_eq!(status_and_body(&result).0, "304");
    assert_eq!(asked.join().unwrap().len(), 2);
}

#[test]
fn a_failure_after_a_redirect_names_the_url_that_failed() {
    let moved = format!("Location: http://127.0.0.1:{DEAD_PORT}/gone\r\n");
    let (port, _) = serving(vec![reply("301 Moved Permanently", &moved, "")]);
    let err = howl_get(&Value::str(format!("http://127.0.0.1:{port}/"))).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    let expected = format!(
        "cannot fetch http://127.0.0.1:{DEAD_PORT}/gone (redirected from http://127.0.0.1:{port}/): could not connect: "
    );
    assert!(err.message.starts_with(&expected), "{}", err.message);
}

#[test]
fn redirects_stop_past_the_limit_and_at_a_scheme_howl_does_not_speak() {
    let loops = vec![reply("302 Found", "Location: /round\r\n", ""); MAX_REDIRECTS + 1];
    let (port, asked) = serving(loops);
    let url = format!("http://127.0.0.1:{port}/");
    let err = howl_get(&Value::str(url.as_str())).unwrap_err();
    assert_eq!(
        err.message,
        format!("cannot fetch {url}: the server redirected more than 20 times")
    );
    assert_eq!(asked.join().unwrap().len(), MAX_REDIRECTS + 1);

    let (port, _) = serving(vec![reply(
        "302 Found",
        "Location: ftp://127.0.0.1/\r\n",
        "",
    )]);
    let url = format!("http://127.0.0.1:{port}/");
    let err = howl_get(&Value::str(url.as_str())).unwrap_err();
    assert_eq!(
        (err.kind, err.message),
        (
            ErrorKind::IOError,
            format!("cannot fetch {url}: the server redirected to ftp://127.0.0.1/, and howl speaks only http:// and https://")
        )
    );
}

#[test]
fn a_non_ascii_header_value_reads_as_utf_8_or_else_latin_1() {
    let response = b"HTTP/1.1 200 OK\r\nX-Utf8: caf\xc3\xa9 \xe2\x9c\x93\r\nX-Latin1: caf\xe9\r\nX-Plain: wow\r\nContent-Length: 0\r\n\r\n";
    let (port, handle) = scripted_server(vec![response.to_vec()]);
    let result = howl_get(&Value::str(format!("http://127.0.0.1:{port}/"))).unwrap();
    handle.join().unwrap();
    let (_, header) = response_parts(result);
    assert_eq!(header("x-utf8"), "café ✓");
    assert_eq!(header("x-latin1"), "café");
    assert_eq!(header("x-plain"), "wow");
}

#[test]
fn a_reply_that_is_not_valid_http_is_an_io_error_not_a_crash() {
    for response in [
        &b"HTTP/1.1 200 OK\r\nX-Bad: a\x01b\r\nContent-Length: 0\r\n\r\n"[..],
        &b"HTTP/1.2 200 OK\r\nContent-Length: 0\r\n\r\n"[..],
        &b"HTTP/1.1 2000 OK\r\nContent-Length: 0\r\n\r\n"[..],
        &b"HTTP/1.1 200 OK\r\nX\xffBad: a\r\nContent-Length: 0\r\n\r\n"[..],
    ] {
        let (port, handle) = scripted_server(vec![response.to_vec()]);
        let url = format!("http://127.0.0.1:{port}/");
        let err = howl_get(&Value::str(url.as_str())).unwrap_err();
        handle.join().unwrap();
        assert_eq!(
            (err.kind, err.message),
            (
                ErrorKind::IOError,
                format!("cannot fetch {url}: the server's reply is not valid HTTP")
            ),
            "{}",
            String::from_utf8_lossy(response)
        );
    }
}
