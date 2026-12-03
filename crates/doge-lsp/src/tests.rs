use lsp_server::{Connection, Message, Notification, Request, RequestId};
use lsp_types::{CompletionParams, DiagnosticSeverity, Url};
use serde_json::json;

use super::*;
use crate::convert::{completions_for, diagnostics_for};

fn uri(path: &str) -> Url {
    Url::parse(path).expect("test uri")
}

#[test]
fn diagnostics_flag_a_bad_program() {
    let diagnostics = diagnostics_for(&uri("file:///tmp/bad.doge"), "bark\nwow\n");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].severity, Some(DiagnosticSeverity::ERROR));
    assert_eq!(diagnostics[0].source.as_deref(), Some("doge"));
}

#[test]
fn a_float_literal_past_the_float_range_is_a_diagnostic() {
    let text = format!("such x = {}.0\nwow\n", "9".repeat(400));
    let diagnostics = diagnostics_for(&uri("file:///tmp/huge.doge"), &text);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].range.start, lsp_types::Position::new(0, 9));
    assert!(diagnostics[0]
        .message
        .starts_with("very float. much big.\n\nthis Float is past the largest Float"));
}

#[test]
fn a_valid_program_has_no_diagnostics() {
    let diagnostics = diagnostics_for(&uri("file:///tmp/ok.doge"), "bark \"hi\"\nwow\n");
    assert!(diagnostics.is_empty());
}

#[test]
fn completion_reads_the_open_buffer() {
    let doc = uri("file:///tmp/buf.doge");
    let mut docs = Documents::default();
    docs.open
        .insert(doc.clone(), "so nerd\nbark nerd.\nwow\n".to_string());

    let params: CompletionParams = serde_json::from_value(json!({
        "textDocument": { "uri": doc },
        "position": { "line": 1, "character": 10 },
    }))
    .expect("completion params");

    let labels: Vec<String> = completions_for(&docs, &params)
        .into_iter()
        .map(|item| item.label)
        .collect();
    assert!(labels.contains(&"sqrt".to_string()));
    assert!(labels.contains(&"floor".to_string()));
}

#[test]
fn main_loop_answers_completion_and_publishes_diagnostics() {
    let (server, client) = Connection::memory();
    let server_thread = std::thread::spawn(move || main_loop(&server));

    let doc = uri("file:///tmp/live.doge");
    client
        .sender
        .send(Message::Notification(Notification::new(
            "textDocument/didOpen".to_string(),
            json!({ "textDocument": {
                "uri": doc, "languageId": "doge", "version": 1, "text": "bark\nwow\n"
            } }),
        )))
        .unwrap();
    client
        .sender
        .send(Message::Request(Request::new(
            RequestId::from(1),
            "textDocument/completion".to_string(),
            json!({ "textDocument": { "uri": doc }, "position": { "line": 0, "character": 4 } }),
        )))
        .unwrap();
    client
        .sender
        .send(Message::Request(Request::new(
            RequestId::from(2),
            "shutdown".to_string(),
            json!(null),
        )))
        .unwrap();
    client
        .sender
        .send(Message::Notification(Notification::new(
            "exit".to_string(),
            json!(null),
        )))
        .unwrap();

    let mut got_diagnostics = false;
    let mut got_completion = false;
    for message in &client.receiver {
        match message {
            Message::Notification(n) if n.method == "textDocument/publishDiagnostics" => {
                got_diagnostics = true;
            }
            Message::Response(r) if r.id == RequestId::from(1) => got_completion = true,
            _ => {}
        }
    }

    server_thread.join().unwrap().unwrap();
    assert!(
        got_diagnostics,
        "server should publish diagnostics on didOpen"
    );
    assert!(
        got_completion,
        "server should answer the completion request"
    );
}

#[test]
fn main_loop_publishes_an_arity_diagnostic() {
    let (server, client) = Connection::memory();
    let server_thread = std::thread::spawn(move || main_loop(&server));

    let text = "such add much a, b:\n    return a + b\nwow\nbark add(1)\nwow\n";
    let messages = [
        Message::Notification(Notification::new(
            "textDocument/didOpen".to_string(),
            json!({ "textDocument": {
                "uri": uri("file:///tmp/arity.doge"), "languageId": "doge", "version": 1, "text": text
            } }),
        )),
        Message::Request(Request::new(
            RequestId::from(1),
            "shutdown".to_string(),
            json!(null),
        )),
        Message::Notification(Notification::new("exit".to_string(), json!(null))),
    ];
    for message in messages {
        client.sender.send(message).unwrap();
    }

    let mut published = Vec::new();
    for message in &client.receiver {
        if let Message::Notification(n) = message {
            if n.method == "textDocument/publishDiagnostics" {
                published.push(n.params.to_string());
            }
        }
    }
    server_thread.join().unwrap().unwrap();
    assert!(
        published
            .iter()
            .any(|params| params.contains("add takes 2 arguments, got 1")),
        "server should publish the arity error, got {published:?}"
    );
}
