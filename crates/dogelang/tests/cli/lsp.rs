use crate::common::doge;

/// Frame one JSON-RPC message the way an LSP client writes it to the server.
fn lsp_frame(body: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{body}", body.len())
}

#[test]
fn lsp_serves_a_session_when_spawned_with_the_stdio_flag() {
    use std::io::Write;
    use std::process::Stdio;

    // VS Code's language client spawns `doge lsp --stdio`; a full
    // initialize → shutdown → exit handshake must succeed under that argv.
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
