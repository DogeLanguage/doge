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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();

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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let client_port = match howl_port(&client).unwrap() {
        Value::Int(port) => port.to_u16().unwrap(),
        _ => panic!("port is an Int"),
    };
    let server = howl_accept(&listener, &Value::None).unwrap();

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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();

    // "é" is two UTF-8 bytes; reading one byte at a time must still yield the
    // whole character, never a split.
    howl_send(&client, &Value::str("é")).unwrap();
    assert_eq!(recv_str(&server, 1).as_deref(), Some("é"));
}

#[test]
fn recv_reports_eof_as_none() {
    let (listener, port) = loopback();
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();
    howl_close(&client).unwrap();
    assert_eq!(recv_str(&server, 16), None);
}

#[test]
fn bytes_round_trip_preserves_non_text_data() {
    let (listener, port) = loopback();
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();

    let payload = vec![0xffu8, 0x00, 0x50, 0x44, 0x46];
    howl_send_bytes(&client, &Value::bytes(&payload)).unwrap();
    assert_eq!(recv_bytes(&server, 16).as_deref(), Some(&payload[..]));
}

#[test]
fn recv_bytes_reports_eof_as_none() {
    let (listener, port) = loopback();
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();
    howl_close(&client).unwrap();
    assert_eq!(recv_bytes(&server, 16), None);
}

#[test]
fn recv_bytes_drains_buffer_left_by_recv_line() {
    let (listener, port) = loopback();
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();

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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();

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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();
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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();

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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();
    howl_send(&client, &Value::str("abcd\rabcd")).unwrap();
    howl_close(&client).unwrap();
    assert_eq!(
        recv_line_capped(&server, 8).unwrap_err().kind,
        ErrorKind::IOError
    );

    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();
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
    let server = howl_accept(&listener, &Value::None).unwrap();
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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();
    howl_send(&client, &Value::str("GET /\r\nBODY\nrest")).unwrap();
    assert_eq!(recv_line_capped(&server, 5).unwrap().to_string(), "GET /");
    assert_eq!(recv_bytes(&server, 2).as_deref(), Some(&b"BO"[..]));
    assert_eq!(recv_line_capped(&server, 5).unwrap().to_string(), "DY");
    assert_eq!(recv_str(&server, 4).as_deref(), Some("rest"));
}

#[test]
fn recv_line_rejects_a_bad_cap() {
    let (listener, port) = loopback();
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let _server = howl_accept(&listener, &Value::None).unwrap();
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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    assert_eq!(
        howl_accept(&client, &Value::None).unwrap_err().kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        howl_send(&listener, &Value::str("x")).unwrap_err().kind,
        ErrorKind::TypeError
    );
    assert_eq!(
        howl_connect(&Value::int(1), &Value::int(port as i64), &Value::None)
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
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::None).unwrap();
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
    let server = howl_accept(&listener, &Value::None).unwrap();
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
    let err = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::None,
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
}

#[test]
fn timeouts_show_their_seconds_as_bark_prints_a_float() {
    assert_eq!(seconds_text(Duration::from_micros(1)), "1e-6 seconds");
    assert_eq!(seconds_text(Duration::from_secs(5)), "5.0 seconds");
    assert_eq!(seconds_text(Duration::from_millis(250)), "0.25 seconds");
}

#[test]
fn accept_with_a_timeout_gives_up_or_hands_over_a_blocking_connection() {
    let (listener, port) = loopback();
    let err = howl_accept(&listener, &Value::Float(0.05)).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert_eq!(
        err.message,
        "howl.accept timed out: no client connected within 0.05 seconds"
    );
    let client = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(port as i64),
        &Value::int(5),
    )
    .unwrap();
    let server = howl_accept(&listener, &Value::int(5)).unwrap();
    howl_set_timeout(&server, &Value::Float(0.1)).unwrap();
    let started = std::time::Instant::now();
    assert!(howl_recv(&server, &Value::int(16)).is_err());
    assert!(
        started.elapsed() >= Duration::from_millis(90),
        "the connection must block"
    );
    howl_send(&client, &Value::str("wow")).unwrap();
    assert_eq!(recv_str(&server, 16).as_deref(), Some("wow"));
}

#[test]
fn connect_and_accept_reject_a_bad_timeout() {
    let (listener, port) = loopback();
    for bad in [Value::int(0), Value::Float(-1.0)] {
        assert_eq!(
            howl_accept(&listener, &bad).unwrap_err().kind,
            ErrorKind::ValueError
        );
        let err =
            howl_connect(&Value::str("127.0.0.1"), &Value::int(port as i64), &bad).unwrap_err();
        assert_eq!(err.kind, ErrorKind::ValueError);
    }
    let (dead, _held) = dead_port();
    let err = howl_connect(
        &Value::str("127.0.0.1"),
        &Value::int(dead as i64),
        &Value::int(5),
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::IOError);
    assert!(!err.message.contains("os error"), "{}", err.message);
}

mod http;
