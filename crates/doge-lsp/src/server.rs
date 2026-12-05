//! The message loop. Client messages and finished dependency fetches arrive on
//! one channel; each is handled on a guarded big-stack thread, so a panic or a
//! deep buffer costs one answer, never the server.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};

use doge_compiler::{DependencyMap, Diagnostic};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use lsp_types::{
    DidChangeTextDocumentParams, DidChangeWatchedFilesParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, DidSaveTextDocumentParams, InitializeParams, MessageType,
    ProgressParams, ProgressParamsValue, ShowMessageParams, Url, WorkDoneProgress,
    WorkDoneProgressBegin, WorkDoneProgressEnd,
};
use serde_json::json;

use crate::analysis::{document_path, Contribution};
use crate::convert::{Encoding, LineIndex};
use crate::deps::Projects;
use crate::guard::{bug_message, guarded};
use crate::{features, Dependencies, Ending, ServerError};

const MANIFEST_FILES: [&str; 2] = ["doge.toml", "doge.lock"];

/// One open buffer, as the editor last sent it.
pub struct Document {
    pub text: String,
    pub version: i32,
}

/// Everything a handler reads or changes. Handlers queue what they send in
/// `outgoing`; the loop sends it once the handler returns.
pub struct State {
    pub encoding: Encoding,
    pub docs: HashMap<Url, Document>,
    pub roots: Vec<PathBuf>,
    pub projects: Projects,
    pub contributions: HashMap<Url, Contribution>,
    pub published: HashMap<Url, Vec<lsp_types::Diagnostic>>,
    outgoing: Vec<Message>,
}

impl State {
    pub fn send(&mut self, message: Message) {
        self.outgoing.push(message);
    }
}

enum Event {
    Client(Message),
    /// The client closed its end (stdin reached EOF).
    ClientGone,
    Fetched {
        root: PathBuf,
        result: Result<DependencyMap, Diagnostic>,
    },
}

pub struct Server<'c> {
    connection: &'c Connection,
    state: State,
    events: mpsc::Receiver<Event>,
    events_in: mpsc::Sender<Event>,
    progress: bool,
    watch: bool,
    next_id: u32,
    shutting_down: bool,
}

impl<'c> Server<'c> {
    pub fn new(
        connection: &'c Connection,
        params: &InitializeParams,
        encoding: Encoding,
        dependencies: Arc<dyn Dependencies>,
    ) -> Server<'c> {
        let (events_in, events) = mpsc::channel();
        let capabilities = &params.capabilities;
        Server {
            connection,
            state: State {
                encoding,
                docs: HashMap::new(),
                roots: workspace_roots(params),
                projects: Projects::new(dependencies),
                contributions: HashMap::new(),
                published: HashMap::new(),
                outgoing: Vec::new(),
            },
            events,
            events_in,
            progress: capabilities
                .window
                .as_ref()
                .and_then(|w| w.work_done_progress)
                .unwrap_or(false),
            watch: capabilities
                .workspace
                .as_ref()
                .and_then(|w| w.did_change_watched_files.as_ref())
                .and_then(|w| w.dynamic_registration)
                .unwrap_or(false),
            next_id: 0,
            shutting_down: false,
        }
    }

    pub fn run(mut self) -> Result<Ending, ServerError> {
        let forward = self.events_in.clone();
        let client = self.connection.receiver.clone();
        std::thread::spawn(move || {
            for message in client {
                if forward.send(Event::Client(message)).is_err() {
                    return;
                }
            }
            let _ = forward.send(Event::ClientGone);
        });
        if self.watch {
            self.watch_files()?;
        }
        while let Ok(event) = self.events.recv() {
            match event {
                Event::Client(Message::Request(request)) => self.request(request)?,
                Event::Client(Message::Notification(notification)) => {
                    if notification.method == "exit" {
                        return Ok(self.ending());
                    }
                    self.notification(notification)?;
                }
                Event::Client(Message::Response(_)) => {}
                Event::ClientGone => return Ok(self.ending()),
                Event::Fetched { root, result } => self.fetched(root, result)?,
            }
        }
        Ok(self.ending())
    }

    fn ending(&self) -> Ending {
        if self.shutting_down {
            Ending::AfterShutdown
        } else {
            Ending::WithoutShutdown
        }
    }

    fn send(&self, message: Message) -> Result<(), ServerError> {
        self.connection.sender.send(message)?;
        Ok(())
    }

    fn request_client(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<(), ServerError> {
        self.next_id += 1;
        let id = RequestId::from(format!("doge-{}", self.next_id));
        self.send(Message::Request(Request::new(
            id,
            method.to_string(),
            params,
        )))
    }

    fn watch_files(&mut self) -> Result<(), ServerError> {
        let watchers: Vec<serde_json::Value> = ["**/*.doge", "**/doge.toml", "**/doge.lock"]
            .iter()
            .map(|glob| json!({ "globPattern": glob }))
            .collect();
        self.request_client(
            "client/registerCapability",
            json!({ "registrations": [{
                "id": "doge-watched-files",
                "method": "workspace/didChangeWatchedFiles",
                "registerOptions": { "watchers": watchers },
            }] }),
        )
    }

    /// Send what the last handler queued, and start any fetch it asked for.
    fn flush(&mut self) -> Result<(), ServerError> {
        for message in std::mem::take(&mut self.state.outgoing) {
            self.send(message)?;
        }
        for root in std::mem::take(&mut self.state.projects.to_fetch) {
            self.start_fetch(root)?;
        }
        Ok(())
    }

    fn request(&mut self, request: Request) -> Result<(), ServerError> {
        let id = request.id.clone();
        if request.method == "shutdown" {
            self.shutting_down = true;
            return self.send(Message::Response(Response::new_ok(id, ())));
        }
        if self.shutting_down {
            return self.send(Message::Response(Response::new_err(
                id,
                ErrorCode::InvalidRequest as i32,
                "doge-lsp is shutting down".to_string(),
            )));
        }
        let method = request.method.clone();
        let state = &mut self.state;
        let response = guarded(move || features::answer(state, request)).unwrap_or_else(|panic| {
            Response::new_err(
                id,
                ErrorCode::InternalError as i32,
                bug_message(&method, &panic),
            )
        });
        self.flush()?;
        self.send(Message::Response(response))
    }

    fn notification(&mut self, notification: Notification) -> Result<(), ServerError> {
        let method = notification.method.clone();
        let state = &mut self.state;
        let outcome = guarded(move || state.notified(notification));
        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(problem)) => self.log(MessageType::WARNING, problem),
            Err(panic) => self.log(MessageType::ERROR, bug_message(&method, &panic)),
        }
        self.flush()
    }

    fn log(&mut self, typ: MessageType, message: String) {
        self.state.send(Message::Notification(Notification::new(
            "window/logMessage".to_string(),
            ShowMessageParams { typ, message },
        )));
    }

    fn start_fetch(&mut self, root: PathBuf) -> Result<(), ServerError> {
        let token = format!("doge-fetch-{}", root.display());
        if self.progress {
            self.request_client("window/workDoneProgress/create", json!({ "token": token }))?;
            self.progress_notify(
                &token,
                WorkDoneProgress::Begin(WorkDoneProgressBegin {
                    title: "Fetching Doge dependencies".to_string(),
                    message: Some(root.display().to_string()),
                    ..Default::default()
                }),
            )?;
        }
        let provider = self.state.projects.provider();
        let done = self.events_in.clone();
        std::thread::spawn(move || {
            let result = guarded(|| provider.fetch(&root)).unwrap_or_else(|panic| {
                Err(Diagnostic::new(
                    doge_compiler::codes::GIT_FAILED,
                    root.join("doge.toml").to_string_lossy(),
                    Default::default(),
                    "",
                    bug_message("a dependency fetch", &panic),
                ))
            });
            let _ = done.send(Event::Fetched { root, result });
        });
        Ok(())
    }

    fn progress_notify(&self, token: &str, progress: WorkDoneProgress) -> Result<(), ServerError> {
        let params = ProgressParams {
            token: lsp_types::NumberOrString::String(token.to_string()),
            value: ProgressParamsValue::WorkDone(progress),
        };
        self.send(Message::Notification(Notification::new(
            "$/progress".to_string(),
            params,
        )))
    }

    fn fetched(
        &mut self,
        root: PathBuf,
        result: Result<DependencyMap, Diagnostic>,
    ) -> Result<(), ServerError> {
        if self.progress {
            let token = format!("doge-fetch-{}", root.display());
            self.progress_notify(
                &token,
                WorkDoneProgress::End(WorkDoneProgressEnd::default()),
            )?;
        }
        self.state.projects.fetched(root.clone(), result);
        let state = &mut self.state;
        if let Err(panic) = guarded(move || state.diagnose_project(&root)) {
            self.log(MessageType::ERROR, bug_message("a finished fetch", &panic));
        }
        self.flush()
    }
}

/// The folders the client opened, which references and rename search.
fn workspace_roots(params: &InitializeParams) -> Vec<PathBuf> {
    let folders: Vec<PathBuf> = params
        .workspace_folders
        .iter()
        .flatten()
        .filter_map(|folder| folder.uri.to_file_path().ok())
        .collect();
    if !folders.is_empty() {
        return folders;
    }
    #[allow(deprecated)]
    params
        .root_uri
        .as_ref()
        .and_then(|uri| uri.to_file_path().ok())
        .into_iter()
        .collect()
}

/// A notification's parameters; a malformed one is reported, never fatal.
macro_rules! read {
    ($notification:expr) => {
        serde_json::from_value($notification.params).map_err(|err| {
            format!(
                "doge-lsp ignored a {} notification it could not read: {err}",
                $notification.method
            )
        })?
    };
}

impl State {
    fn notified(&mut self, notification: Notification) -> Result<(), String> {
        match notification.method.as_str() {
            "textDocument/didOpen" => {
                let params: DidOpenTextDocumentParams = read!(notification);
                let doc = params.text_document;
                self.docs.insert(
                    doc.uri.clone(),
                    Document {
                        text: doc.text,
                        version: doc.version,
                    },
                );
                self.changed(&doc.uri);
            }
            "textDocument/didChange" => {
                let params: DidChangeTextDocumentParams = read!(notification);
                let uri = params.text_document.uri;
                let encoding = self.encoding;
                let Some(doc) = self.docs.get_mut(&uri) else {
                    return Err(format!("doge-lsp got a change to {uri}, which is not open"));
                };
                for change in params.content_changes {
                    match change.range {
                        Some(range) => {
                            let index = LineIndex::new(&doc.text, encoding);
                            let start = index.offset(range.start);
                            let end = index.offset(range.end).max(start);
                            doc.text.replace_range(start..end, &change.text);
                        }
                        None => doc.text = change.text,
                    }
                }
                doc.version = params.text_document.version;
                self.changed(&uri);
            }
            "textDocument/didSave" => {
                let params: DidSaveTextDocumentParams = read!(notification);
                self.changed(&params.text_document.uri);
            }
            "textDocument/didClose" => {
                let params: DidCloseTextDocumentParams = read!(notification);
                let uri = params.text_document.uri;
                self.docs.remove(&uri);
                let old = self.contributions.remove(&uri);
                self.republish_after(old);
                self.diagnose_dependents(Path::new(&document_path(&uri)));
            }
            "workspace/didChangeWatchedFiles" => {
                let params: DidChangeWatchedFilesParams = read!(notification);
                let mut manifest = false;
                for change in params.changes {
                    let path = PathBuf::from(document_path(&change.uri));
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default();
                    if MANIFEST_FILES.contains(&name) {
                        manifest = true;
                    } else if !self.docs.contains_key(&change.uri) {
                        self.diagnose_dependents(&path);
                    }
                }
                if manifest {
                    self.projects.forget();
                    self.diagnose_all();
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The open file `uri` changed: check it and every open file importing it.
    fn changed(&mut self, uri: &Url) {
        self.diagnose(uri);
        let path = PathBuf::from(document_path(uri));
        let dependents: Vec<Url> = self
            .contributions
            .iter()
            .filter(|(other, c)| {
                *other != uri && c.covers.contains(&crate::analysis::normalize(&path))
            })
            .map(|(other, _)| other.clone())
            .collect();
        for other in dependents {
            self.diagnose(&other);
        }
    }

    /// The fetch for the project at `root` finished: check its open files.
    fn diagnose_project(&mut self, root: &Path) {
        let inside: Vec<Url> = self
            .docs
            .keys()
            .filter(|uri| {
                std::fs::canonicalize(document_path(uri)).is_ok_and(|path| path.starts_with(root))
            })
            .cloned()
            .collect();
        for uri in inside {
            self.diagnose(&uri);
        }
    }
}
