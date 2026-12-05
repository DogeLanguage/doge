//! An in-memory client drives the real server loop: every test speaks the
//! protocol, so it covers the wire format and the dispatch as well as the answer.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use doge_compiler::{DependencyMap, Diagnostic};
use lsp_server::{Connection, Message, Notification, Request, RequestId, Response};
use serde_json::{json, Value};

use crate::{serve, Dependencies, Ending, Resolution, ServerError};

mod actions;
mod diagnostics;
mod features;
mod protocol;

/// No project dependencies anywhere.
pub struct NoDependencies;

impl Dependencies for NoDependencies {
    fn resolve(&self, _root: &Path) -> Resolution {
        Resolution::Ready(DependencyMap::new())
    }

    fn fetch(&self, _root: &Path) -> Result<DependencyMap, Diagnostic> {
        Ok(DependencyMap::new())
    }
}

/// A scratch workspace directory, removed on drop.
pub struct Workspace {
    pub root: PathBuf,
}

impl Workspace {
    pub fn new(tag: &str) -> Workspace {
        let root = std::env::temp_dir().join(format!("doge-lsp-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create the workspace");
        let canonical = std::fs::canonicalize(root).expect("canonical workspace");
        let plain = canonical
            .to_str()
            .and_then(|path| path.strip_prefix(r"\\?\"))
            .map(PathBuf::from);
        Workspace {
            root: plain.unwrap_or(canonical),
        }
    }

    pub fn file(&self, name: &str, text: &str) -> String {
        let path = self.root.join(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
        std::fs::write(&path, text).expect("write a workspace file");
        self.uri(name)
    }

    pub fn uri(&self, name: &str) -> String {
        lsp_types::Url::from_file_path(self.root.join(name))
            .expect("a file uri")
            .to_string()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub struct Client {
    connection: Connection,
    server: Option<JoinHandle<Result<Ending, ServerError>>>,
    next_id: i32,
    /// Notifications the server sent, oldest first.
    pub notifications: Vec<Notification>,
    /// Requests the server sent the client.
    pub server_requests: Vec<Request>,
    pub initialize_result: Value,
}

impl Client {
    pub fn start(capabilities: Value, root: Option<&Path>) -> Client {
        Client::with(capabilities, root, Arc::new(NoDependencies))
    }

    pub fn with(
        capabilities: Value,
        root: Option<&Path>,
        dependencies: Arc<dyn Dependencies>,
    ) -> Client {
        let (server, connection) = Connection::memory();
        let handle = std::thread::spawn(move || serve(&server, dependencies));
        let mut client = Client {
            connection,
            server: Some(handle),
            next_id: 0,
            notifications: Vec::new(),
            server_requests: Vec::new(),
            initialize_result: Value::Null,
        };
        let folders: Vec<Value> = root
            .iter()
            .map(|root| {
                let uri = lsp_types::Url::from_file_path(root).expect("a folder uri");
                json!({ "uri": uri, "name": "ws" })
            })
            .collect();
        let response = client.request(
            "initialize",
            json!({ "capabilities": capabilities, "workspaceFolders": folders }),
        );
        client.initialize_result = response.result.expect("initialize succeeds");
        client.notify("initialized", json!({}));
        client
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.connection
            .sender
            .send(Message::Notification(Notification::new(
                method.to_string(),
                params,
            )))
            .expect("the server is listening");
    }

    pub fn request(&mut self, method: &str, params: Value) -> Response {
        self.next_id += 1;
        let id = RequestId::from(self.next_id);
        self.connection
            .sender
            .send(Message::Request(Request::new(
                id.clone(),
                method.to_string(),
                params,
            )))
            .expect("the server is listening");
        loop {
            match self.receive(Duration::from_secs(30)) {
                Some(Message::Response(response)) if response.id == id => return response,
                Some(_) => {}
                None => panic!("no answer to {method}"),
            }
        }
    }

    /// The next message, recording notifications and answering server requests.
    fn receive(&mut self, wait: Duration) -> Option<Message> {
        let message = self.connection.receiver.recv_timeout(wait).ok()?;
        match &message {
            Message::Notification(notification) => self.notifications.push(notification.clone()),
            Message::Request(request) => {
                self.server_requests.push(request.clone());
                let reply = Response::new_ok(request.id.clone(), Value::Null);
                self.connection
                    .sender
                    .send(Message::Response(reply))
                    .expect("the server is listening");
            }
            Message::Response(_) => {}
        }
        Some(message)
    }

    /// Wait until every message the server sent before now is recorded.
    pub fn sync(&mut self) {
        let _ = self.request("doge/sync", Value::Null);
    }

    /// Wait (up to a timeout) for a notification `accept` matches.
    pub fn wait_for(&mut self, accept: impl Fn(&Notification) -> bool) -> Notification {
        if let Some(found) = self.notifications.iter().find(|n| accept(n)) {
            return found.clone();
        }
        loop {
            match self.receive(Duration::from_secs(30)) {
                Some(Message::Notification(n)) if accept(&n) => return n,
                Some(_) => {}
                None => panic!("the awaited notification never came"),
            }
        }
    }

    pub fn open(&self, uri: &str, text: &str) {
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "doge", "version": 1, "text": text } }),
        );
    }

    /// The diagnostics last published for `uri`, if any were.
    pub fn diagnostics(&mut self, uri: &str) -> Option<Vec<Value>> {
        self.sync();
        self.notifications
            .iter()
            .rev()
            .filter(|n| n.method == "textDocument/publishDiagnostics")
            .find(|n| n.params["uri"] == uri)
            .map(|n| {
                n.params["diagnostics"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
    }

    /// The result of `method` at `line`:`character` of `uri`.
    pub fn at(
        &mut self,
        method: &str,
        uri: &str,
        line: u32,
        character: u32,
        extra: Value,
    ) -> Value {
        let mut params = json!({
            "textDocument": { "uri": uri },
            "position": { "line": line, "character": character },
        });
        if let (Some(params), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
            params.extend(extra.clone());
        }
        let response = self.request(method, params);
        match response.error {
            Some(error) => json!({ "error": error.message, "code": error.code }),
            None => response.result.unwrap_or(Value::Null),
        }
    }

    pub fn shutdown(mut self) {
        self.request("shutdown", Value::Null);
        self.notify("exit", Value::Null);
        assert_eq!(self.end(), Ending::AfterShutdown);
    }

    /// How the server ended once this client sends nothing more and goes away.
    pub fn end(mut self) -> Ending {
        let server = self.server.take().expect("the server thread");
        drop(self);
        server
            .join()
            .expect("the server thread ends")
            .expect("the server ends without a transport error")
    }
}
