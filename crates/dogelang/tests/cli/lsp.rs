use crate::common::doge;

fn lsp_frame(body: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{body}", body.len())
}

#[test]
fn lsp_serves_a_session_when_spawned_with_the_stdio_flag() {
    use std::io::Write;
    use std::process::Stdio;

    // VS Code's language client spawns `doge lsp --stdio`.
    let session = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#,
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#,
        r#"{"jsonrpc":"2.0","method":"exit"}"#,
    ]
    .map(lsp_frame)
    .concat();
    let mut child = doge()
        .args(["lsp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the doge binary should start");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(session.as_bytes())
        .expect("write the session");
    let output = child.wait_with_output().expect("the server should exit");

    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert!(output.status.success(), "server failed:\n{stderr}");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains(r#""capabilities""#),
        "should answer initialize, got:\n{stdout}"
    );
}

/// A live `doge lsp` process: frames go in on stdin, and each message it writes
/// comes back as its JSON text.
pub(crate) struct Session {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    messages: std::sync::mpsc::Receiver<String>,
}

impl Session {
    pub(crate) fn start(mut command: std::process::Command) -> Session {
        use std::io::{BufRead, BufReader, Read};
        use std::process::Stdio;

        let mut child = command
            .args(["lsp", "--stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the doge binary should start");
        let stdin = child.stdin.take().expect("piped stdin");
        let mut stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        let (sender, messages) = std::sync::mpsc::channel();
        std::thread::spawn(move || loop {
            let mut length = 0;
            let mut header = String::new();
            while stdout.read_line(&mut header).is_ok_and(|read| read > 0) {
                if header == "\r\n" {
                    break;
                }
                if let Some(value) = header.strip_prefix("Content-Length: ") {
                    length = value.trim().parse().unwrap_or(0);
                }
                header.clear();
            }
            let mut body = vec![0; length];
            if length == 0 || stdout.read_exact(&mut body).is_err() {
                return;
            }
            if sender
                .send(String::from_utf8_lossy(&body).into_owned())
                .is_err()
            {
                return;
            }
        });
        Session {
            child,
            stdin,
            messages,
        }
    }

    pub(crate) fn send(&mut self, body: &str) {
        use std::io::Write;
        self.stdin
            .write_all(lsp_frame(body).as_bytes())
            .expect("write to the server");
    }

    /// The first message `accept` matches, waiting up to a minute.
    pub(crate) fn wait_for(&self, accept: impl Fn(&str) -> bool) -> String {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match self.messages.recv_timeout(left) {
                Ok(message) if accept(&message) => return message,
                Ok(_) => {}
                Err(_) => panic!("the server never sent the awaited message"),
            }
        }
    }

    pub(crate) fn finish(mut self) {
        self.send(r#"{"jsonrpc":"2.0","id":99,"method":"shutdown"}"#);
        self.send(r#"{"jsonrpc":"2.0","method":"exit"}"#);
        let status = self.child.wait().expect("the server should exit");
        assert!(status.success(), "the server failed: {status}");
    }
}

#[test]
fn malformed_params_get_an_error_and_the_server_keeps_serving() {
    let mut session = Session::start(doge());
    session.send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"general":{"positionEncodings":["utf-8"]}}}}"#);
    let initialized = session.wait_for(|m| m.contains(r#""id":1"#));
    assert!(
        initialized.contains(r#""positionEncoding":"utf-8""#),
        "{initialized}"
    );
    session.send(r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#);
    session.send(
        r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":7}}"#,
    );
    let refused = session.wait_for(|m| m.contains(r#""id":2"#));
    assert!(refused.contains("-32602"), "{refused}");
    session.finish();
}

/// Without a `shutdown` first, the server exits 1 (the LSP spec), whether the
/// client sends `exit` or just goes away, and it never outlives its client.
#[test]
fn ending_without_shutdown_exits_one() {
    const INIT: &str =
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#;
    const INITIALIZED: &str = r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#;
    for ending in [Some(r#"{"jsonrpc":"2.0","method":"exit"}"#), None] {
        let mut session = Session::start(doge());
        session.send(INIT);
        session.wait_for(|m| m.contains(r#""id":1"#));
        session.send(INITIALIZED);
        if let Some(exit) = ending {
            session.send(exit);
        }
        let Session {
            mut child, stdin, ..
        } = session;
        drop(stdin);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let status = loop {
            if let Some(status) = child.try_wait().expect("poll the server") {
                break status;
            }
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                panic!("the server outlived its client ({ending:?})");
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert_eq!(status.code(), Some(1), "{ending:?}");
    }
}
