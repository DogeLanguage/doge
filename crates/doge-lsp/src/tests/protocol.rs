use std::sync::Arc;

use serde_json::{json, Value};

use super::*;
use crate::convert::{Encoding, LineIndex};

#[test]
fn the_server_negotiates_utf8_when_offered_and_utf16_otherwise() {
    let utf8 = Client::start(
        json!({ "general": { "positionEncodings": ["utf-16", "utf-8"] } }),
        None,
    );
    assert_eq!(
        utf8.initialize_result["capabilities"]["positionEncoding"],
        "utf-8"
    );
    assert_eq!(utf8.initialize_result["serverInfo"]["name"], "doge");
    utf8.shutdown();
    let default = Client::start(json!({}), None);
    assert_eq!(
        default.initialize_result["capabilities"]["positionEncoding"],
        "utf-16"
    );
    default.shutdown();
}

#[test]
fn positions_count_the_negotiated_units_past_non_bmp_text() {
    let text = "bark \"🐶é\" + x\nwow\n";
    let x = text.find('x').expect("an x") as u32;
    let utf16 = LineIndex::new(text, Encoding::Utf16);
    assert_eq!(utf16.position(x), lsp_types::Position::new(0, 13));
    assert_eq!(utf16.offset(lsp_types::Position::new(0, 13)), x as usize);
    let utf8 = LineIndex::new(text, Encoding::Utf8);
    assert_eq!(utf8.position(x), lsp_types::Position::new(0, x));
    assert_eq!(utf8.offset(lsp_types::Position::new(0, x)), x as usize);
    assert_eq!(
        utf16.offset(lsp_types::Position::new(0, 99)),
        text.find('\n').expect("a newline")
    );
    assert_eq!(utf16.offset(lsp_types::Position::new(9, 0)), text.len());
}

#[test]
fn malformed_params_are_invalid_params_and_the_server_lives_on() {
    let mut client = Client::start(json!({}), None);
    let response = client.request("textDocument/hover", json!({ "textDocument": 7 }));
    let error = response.error.expect("an error");
    assert_eq!(error.code, lsp_server::ErrorCode::InvalidParams as i32);
    client.notify("textDocument/didOpen", json!({ "nonsense": true }));
    let unknown = client.request("doge/nothing", Value::Null);
    assert_eq!(
        unknown.error.expect("an error").code,
        lsp_server::ErrorCode::MethodNotFound as i32
    );
    let warned = client.wait_for(|n| n.method == "window/logMessage");
    assert!(warned.params["message"]
        .as_str()
        .is_some_and(|m| m.contains("textDocument/didOpen")));
    client.shutdown();
}

/// Panics while resolving, as a compiler bug inside a request would.
struct Panicking;

impl Dependencies for Panicking {
    fn resolve(&self, _root: &Path) -> Resolution {
        panic!("compiler bug: resolve exploded")
    }

    fn fetch(&self, _root: &Path) -> Result<DependencyMap, Diagnostic> {
        panic!("compiler bug: fetch exploded")
    }
}

#[test]
fn a_panic_inside_a_request_is_an_internal_error_not_a_dead_server() {
    let workspace = Workspace::new("panic");
    workspace.file(
        "doge.toml",
        "[package]\nname = \"pup\"\nversion = \"0.1.0\"\n",
    );
    let main = workspace.file("main.doge", "bark 1\nwow\n");
    let mut client = Client::with(json!({}), None, Arc::new(Panicking));
    client.open(&main, "bark 1\nwow\n");
    let hover = client.at("textDocument/hover", &main, 0, 0, json!({}));
    assert_eq!(hover["code"], lsp_server::ErrorCode::InternalError as i32);
    let message = hover["error"].as_str().unwrap_or_default();
    assert!(message.starts_with("very bug. much sorry."), "{message}");
    assert!(message.contains("textDocument/hover"), "{message}");
    let logged = client.wait_for(|n| n.method == "window/logMessage");
    assert!(logged.params["message"]
        .as_str()
        .is_some_and(|m| m.contains("didOpen")));
    let still_alive = client.request("doge/nothing", Value::Null);
    assert!(still_alive.error.is_some());
    client.shutdown();
}

#[test]
fn requests_after_shutdown_are_refused() {
    let mut client = Client::start(json!({}), None);
    client.request("shutdown", Value::Null);
    let late = client.request("textDocument/hover", json!({}));
    assert_eq!(
        late.error.expect("an error").code,
        lsp_server::ErrorCode::InvalidRequest as i32
    );
    client.notify("exit", Value::Null);
    assert_eq!(client.end(), Ending::AfterShutdown);
}

#[test]
fn ending_without_shutdown_is_reported_whether_exit_comes_or_the_client_goes() {
    let client = Client::start(json!({}), None);
    client.notify("exit", Value::Null);
    assert_eq!(client.end(), Ending::WithoutShutdown);
    assert_eq!(
        Client::start(json!({}), None).end(),
        Ending::WithoutShutdown
    );
}

#[test]
fn file_watching_is_registered_when_the_client_can() {
    let mut client = Client::start(
        json!({ "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } } }),
        None,
    );
    client.sync();
    let registration = client
        .server_requests
        .iter()
        .find(|r| r.method == "client/registerCapability")
        .expect("a registration");
    let watchers = &registration.params["registrations"][0]["registerOptions"]["watchers"];
    assert_eq!(watchers[0]["globPattern"], "**/*.doge");
    client.shutdown();
}
