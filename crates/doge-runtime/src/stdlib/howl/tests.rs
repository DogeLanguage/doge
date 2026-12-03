use super::*;
use crate::error::ErrorKind;
use bigdecimal::ToPrimitive;
use std::thread;
use std::time::Duration;

fn loopback() -> (Value, u16) {
    let listener = howl_listen(&Value::str("127.0.0.1"), &Value::int(0)).unwrap();
    let port = match howl_port(&listener).unwrap() {
        Value::Int(p) => p.to_u16().unwrap(),
        _ => panic!("port is an Int"),
    };
    (listener, port)
}

fn recv_str(conn: &Value, n: i64) -> Option<String> {
    match howl_recv(conn, &Value::int(n)).unwrap() {
        Value::Str(s) => Some(s.to_string()),
        Value::None => None,
        other => panic!("recv gave {}", other.type_name()),
    }
}

fn recv_bytes(conn: &Value, n: i64) -> Option<Vec<u8>> {
    match howl_recv_bytes(conn, &Value::int(n)).unwrap() {
        Value::Bytes(b) => Some(b.to_vec()),
        Value::None => None,
        other => panic!("recv_bytes gave {}", other.type_name()),
    }
}

#[test]
fn tcp_round_trip_and_close() {
    let (listener, port) = loopback();
    // connect() succeeds into the backlog before accept(), so one thread can
    // drive both ends.
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();

    howl_send(&client, &Value::str("much hello\n")).unwrap();
    assert_eq!(
        howl_recv_line(&server, &Value::None).unwrap().to_string(),
        "much hello"
    );

    howl_send(&server, &Value::str("wow\n")).unwrap();
    assert_eq!(
        howl_recv_line(&client, &Value::None).unwrap().to_string(),
        "wow"
    );

    howl_close(&server).unwrap();
    assert!(matches!(
        howl_recv_line(&client, &Value::None).unwrap(),
        Value::None
    ));

    assert_eq!(
        howl_send(&server, &Value::str("x")).unwrap_err().kind,
        ErrorKind::IOError
    );
    howl_close(&server).unwrap();
}

#[test]
fn peer_reports_remote_host_and_port() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let client_port = match howl_port(&client).unwrap() {
        Value::Int(port) => port.to_u16().unwrap(),
        _ => panic!("port is an Int"),
    };
    let server = howl_accept(&listener).unwrap();

    let Value::Dict(peer) = howl_peer(&server).unwrap() else {
        panic!("peer is a Dict");
    };
    let peer = peer.borrow();
    assert!(matches!(
        peer.get("host"),
        Some(Value::Str(host)) if host.as_ref() == "127.0.0.1"
    ));
    assert!(matches!(
        peer.get("port"),
        Some(Value::Int(port)) if port.to_u16() == Some(client_port)
    ));
    drop(peer);

    assert_eq!(howl_peer(&listener).unwrap_err().kind, ErrorKind::TypeError);
    howl_close(&server).unwrap();
    assert_eq!(howl_peer(&server).unwrap_err().kind, ErrorKind::IOError);
}

#[test]
fn recv_reassembles_a_split_multibyte_character() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();

    // "é" is two UTF-8 bytes; reading one byte at a time must still yield the
    // whole character, never a split.
    howl_send(&client, &Value::str("é")).unwrap();
    assert_eq!(recv_str(&server, 1).as_deref(), Some("é"));
}

#[test]
fn recv_reports_eof_as_none() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();
    howl_close(&client).unwrap();
    assert_eq!(recv_str(&server, 16), None);
}

#[test]
fn bytes_round_trip_preserves_non_text_data() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();

    let payload = vec![0xffu8, 0x00, 0x50, 0x44, 0x46];
    howl_send_bytes(&client, &Value::bytes(&payload)).unwrap();
    assert_eq!(recv_bytes(&server, 16).as_deref(), Some(&payload[..]));
}

#[test]
fn recv_bytes_reports_eof_as_none() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();
    howl_close(&client).unwrap();
    assert_eq!(recv_bytes(&server, 16), None);
}

#[test]
fn recv_bytes_drains_buffer_left_by_recv_line() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();

    // A header line then a byte body arriving in one write: recv_line consumes
    // the line and over-reads the body into the buffer, which recv_bytes must
    // hand back rather than drop.
    howl_send(&client, &Value::str("Head: v\r\nBODY")).unwrap();
    assert_eq!(
        howl_recv_line(&server, &Value::None).unwrap().to_string(),
        "Head: v"
    );
    assert_eq!(recv_bytes(&server, 4).as_deref(), Some(&b"BODY"[..]));
}

#[test]
fn recv_caps_text_buffered_by_recv_line_at_a_character_boundary() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();

    howl_send(&client, &Value::str("head\nabcé€x")).unwrap();
    howl_close(&client).unwrap();
    assert_eq!(
        howl_recv_line(&server, &Value::None).unwrap().to_string(),
        "head"
    );
    assert_eq!(recv_str(&server, 2).as_deref(), Some("ab"));
    assert_eq!(recv_str(&server, 2).as_deref(), Some("c"));
    assert_eq!(recv_str(&server, 1).as_deref(), Some("é"));
    assert_eq!(recv_str(&server, 3).as_deref(), Some("€"));
    assert_eq!(recv_str(&server, 64).as_deref(), Some("x"));
    assert_eq!(recv_str(&server, 64), None);
}

#[test]
fn a_huge_max_bytes_reads_without_a_huge_buffer() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();
    let huge = 1i64 << 62;
    howl_send(&client, &Value::str("much data")).unwrap();
    assert_eq!(recv_str(&server, huge).as_deref(), Some("much data"));
    howl_send_bytes(&client, &Value::bytes(b"wow")).unwrap();
    assert_eq!(recv_bytes(&server, huge).as_deref(), Some(&b"wow"[..]));
}

fn recv_line_capped(conn: &Value, cap: i64) -> DogeResult {
    howl_recv_line(conn, &Value::int(cap))
}

#[test]
fn recv_line_cap_counts_content_without_the_terminator() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();

    howl_send(&client, &Value::str("ab\nabcd\nabcd\r\n")).unwrap();
    assert_eq!(recv_line_capped(&server, 4).unwrap().to_string(), "ab");
    assert_eq!(recv_line_capped(&server, 4).unwrap().to_string(), "abcd");
    assert_eq!(recv_line_capped(&server, 4).unwrap().to_string(), "abcd");

    // A '\r' at the cap boundary waits for the next byte before counting.
    howl_send(&client, &Value::str("wxyz\r")).unwrap();
    thread::sleep(Duration::from_millis(50));
    howl_send(&client, &Value::str("\n")).unwrap();
    assert_eq!(recv_line_capped(&server, 4).unwrap().to_string(), "wxyz");

    howl_send(&client, &Value::str("abcde\n")).unwrap();
    let err = recv_line_capped(&server, 4).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert_eq!(err.message, "howl.recv_line: line exceeded 4 bytes");
}

#[test]
fn recv_line_cap_applies_to_a_final_line_at_eof() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();
    howl_send(&client, &Value::str("abcd\rabcd")).unwrap();
    howl_close(&client).unwrap();
    assert_eq!(
        recv_line_capped(&server, 8).unwrap_err().kind,
        ErrorKind::IOError
    );

    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();
    howl_send(&client, &Value::str("abcde")).unwrap();
    howl_close(&client).unwrap();
    assert_eq!(recv_line_capped(&server, 5).unwrap().to_string(), "abcde");
    assert!(matches!(recv_line_capped(&server, 5).unwrap(), Value::None));
}

#[test]
fn recv_line_cap_stops_reading_a_flood_without_newline() {
    let (listener, port) = loopback();
    let flooder = thread::spawn(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let chunk = vec![b'x'; 64 * 1024];
        // Far more than the cap; the writer blocks once the receiver stops
        // reading and errors out when it closes.
        for _ in 0..1024 {
            if stream.write_all(&chunk).is_err() {
                break;
            }
        }
    });
    let server = howl_accept(&listener).unwrap();
    let Value::Socket(sock) = &server else {
        panic!("accept gives a Socket");
    };
    // An unbounded read would wait for a newline that never comes; the timeout
    // turns that into a different error instead of a hung test.
    if let SocketState::Conn { stream, .. } = &*sock.state.borrow() {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
    }

    let err = recv_line_capped(&server, 16384).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert_eq!(err.message, "howl.recv_line: line exceeded 16384 bytes");
    if let SocketState::Conn { buf, .. } = &*sock.state.borrow() {
        assert!(buf.is_empty());
    }
    howl_close(&server).unwrap();
    flooder.join().unwrap();
}

#[test]
fn recv_line_cap_keeps_bytes_after_the_line_buffered() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();
    howl_send(&client, &Value::str("GET /\r\nBODY\nrest")).unwrap();
    assert_eq!(recv_line_capped(&server, 5).unwrap().to_string(), "GET /");
    assert_eq!(recv_bytes(&server, 2).as_deref(), Some(&b"BO"[..]));
    assert_eq!(recv_line_capped(&server, 5).unwrap().to_string(), "DY");
    assert_eq!(recv_str(&server, 4).as_deref(), Some("rest"));
}

#[test]
fn recv_line_rejects_a_bad_cap() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let _server = howl_accept(&listener).unwrap();
    let err = howl_recv_line(&client, &Value::str("16")).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeError);
    assert_eq!(err.message, "howl.recv_line needs an Int, got a Str");
    for bad in [0, -3] {
        let err = recv_line_capped(&client, bad).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
        assert_eq!(
            err.message,
            format!("howl.recv_line needs a positive byte count, got {bad}")
        );
    }
}

#[test]
fn recv_bytes_and_send_bytes_reject_bad_args() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    assert_eq!(
        howl_send_bytes(&listener, &Value::bytes(b"x"))
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        howl_send_bytes(&client, &Value::str("x")).unwrap_err().kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        howl_recv_bytes(&client, &Value::int(0)).unwrap_err().kind,
        ErrorKind::ValueError
    );
}

#[test]
fn wrong_socket_role_and_types_are_catchable() {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    assert_eq!(howl_accept(&client).unwrap_err().kind, ErrorKind::TypeError);
    assert_eq!(
        howl_send(&listener, &Value::str("x")).unwrap_err().kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        howl_connect(&Value::int(1), &Value::int(port as i64))
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        howl_send(&Value::int(1), &Value::str("x"))
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        howl_recv(&client, &Value::int(0)).unwrap_err().kind,
        ErrorKind::ValueError
    );
    assert_eq!(
        howl_listen(&Value::str("127.0.0.1"), &Value::int(99999))
            .unwrap_err()
            .kind,
        ErrorKind::ValueError
    );
}

fn timed_pair() -> (Value, Value, Value) {
    let (listener, port) = loopback();
    let client = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap();
    let server = howl_accept(&listener).unwrap();
    howl_set_timeout(&server, &Value::Float(0.02)).unwrap();
    (listener, client, server)
}

#[test]
fn timeout_fires_as_io_error_on_every_recv() {
    let (_listener, _client, server) = timed_pair();
    let err = howl_recv(&server, &Value::int(16)).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert_eq!(
        err.message,
        "howl.recv timed out: no data arrived for 0.02 seconds"
    );
    let err = howl_recv_bytes(&server, &Value::int(16)).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert!(err.message.starts_with("howl.recv_bytes timed out"));
    let err = howl_recv_line(&server, &Value::None).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert!(err.message.starts_with("howl.recv_line timed out"));
}

#[test]
fn data_before_the_timeout_is_returned_normally() {
    let (_listener, client, server) = timed_pair();
    howl_set_timeout(&server, &Value::int(5)).unwrap();
    howl_send(&client, &Value::str("wow\nmuch")).unwrap();
    assert_eq!(
        howl_recv_line(&server, &Value::None).unwrap().to_string(),
        "wow"
    );
    assert_eq!(recv_str(&server, 16).as_deref(), Some("much"));
}

#[test]
#[cfg(not(windows))]
fn timed_out_recv_line_keeps_its_partial_line() {
    let (_listener, client, server) = timed_pair();
    howl_send(&client, &Value::str("much ")).unwrap();
    let err = howl_recv_line(&server, &Value::None).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    howl_send(&client, &Value::str("wow\n")).unwrap();
    assert_eq!(
        howl_recv_line(&server, &Value::None).unwrap().to_string(),
        "much wow"
    );
}

#[test]
#[cfg(not(windows))]
fn timed_out_recv_keeps_a_partial_character() {
    let (_listener, client, server) = timed_pair();
    let e_acute = "é".as_bytes();
    howl_send_bytes(&client, &Value::bytes(&e_acute[..1])).unwrap();
    assert_eq!(
        howl_recv(&server, &Value::int(16)).unwrap_err().kind,
        ErrorKind::IOError
    );
    howl_send_bytes(&client, &Value::bytes(&e_acute[1..])).unwrap();
    assert_eq!(recv_str(&server, 16).as_deref(), Some("é"));
}

#[test]
fn none_clears_the_timeout() {
    let (listener, port) = loopback();
    let writer = thread::spawn(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        thread::sleep(Duration::from_millis(100));
        stream.write_all(b"late\n").unwrap();
    });
    let server = howl_accept(&listener).unwrap();
    howl_set_timeout(&server, &Value::Float(0.02)).unwrap();
    howl_set_timeout(&server, &Value::None).unwrap();
    assert_eq!(
        howl_recv_line(&server, &Value::None).unwrap().to_string(),
        "late"
    );
    writer.join().unwrap();
}

#[test]
fn set_timeout_rejects_bad_seconds() {
    let (_listener, _client, server) = timed_pair();
    for bad in [
        Value::int(0),
        Value::Float(0.0),
        Value::int(-1),
        Value::Float(f64::NAN),
        Value::Float(f64::INFINITY),
        Value::Float(1e300),
    ] {
        assert_eq!(
            howl_set_timeout(&server, &bad).unwrap_err().kind,
            ErrorKind::ValueError,
            "{bad:?} should be a ValueError"
        );
    }
    assert_eq!(
        howl_set_timeout(&server, &Value::str("soon"))
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        howl_set_timeout(&Value::int(1), &Value::int(1))
            .unwrap_err()
            .kind,
        ErrorKind::TypeError
    );
}

#[test]
fn set_timeout_rejects_listeners_and_closed_sockets() {
    let (listener, _client, server) = timed_pair();
    let err = howl_set_timeout(&listener, &Value::int(1)).unwrap_err();
    assert_eq!(err.kind, ErrorKind::TypeError);
    assert_eq!(
        err.message,
        "howl.set_timeout needs a connection, not a listening socket"
    );
    howl_close(&server).unwrap();
    assert_eq!(
        howl_set_timeout(&server, &Value::int(1)).unwrap_err().kind,
        ErrorKind::IOError
    );
}

/// A loopback port nothing listens on that no parallel test can be handed:
/// the listener is gone, but the connection it accepted keeps the port bound
/// until the returned streams drop.
fn dead_port() -> (u16, [std::net::TcpStream; 2]) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let (server, _) = listener.accept().unwrap();
    (port, [client, server])
}

#[test]
fn connection_refused_is_a_catchable_io_error() {
    let (port, _held) = dead_port();
    let err = howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64)).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
}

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
                .get("status")
                .is_some_and(|v| crate::values_equal(v, &Value::int(404))));
            assert!(matches!(entries.get("body"), Some(Value::Str(s)) if &**s == "much not found"));
        }
        other => panic!("expected a Dict, got {}", other.type_name()),
    }
}

#[test]
fn http_get_on_a_dead_port_is_a_catchable_io_error() {
    let (port, _held) = dead_port();
    let err = howl_get(&Value::str(format!("http://127.0.0.1:{port}/"))).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
}

/// Captures the whole request, including any `Content-Length` body, and replies
/// `200 OK` with a JSON content type.
fn capture_server() -> (u16, thread::JoinHandle<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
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
        let body = "wow ok";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes());
        String::from_utf8_lossy(&request).into_owned()
    });
    (port, handle)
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
    assert!(request.contains("Authorization: Bearer secret\r\n"));
    assert!(request.contains("Content-Type: application/json\r\n"));
    assert!(request.ends_with("{\"much\":\"json\"}"));

    match result {
        Value::Dict(entries) => {
            let entries = entries.borrow();
            assert!(entries
                .get("status")
                .is_some_and(|v| crate::values_equal(v, &Value::int(200))));
            let headers = match entries.get("headers") {
                Some(Value::Dict(h)) => h.borrow(),
                other => panic!("expected a headers Dict, got {other:?}"),
            };
            assert!(matches!(
                headers.get("content-type"),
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
            let headers = match entries.get("headers") {
                Some(Value::Dict(h)) => h.borrow(),
                other => panic!("expected a headers Dict, got {other:?}"),
            };
            assert!(headers.get("content-type").is_some());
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
    let (port, _held) = dead_port();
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
}
