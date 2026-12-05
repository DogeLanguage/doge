//! The Doge language server. Every language decision lives in `doge-compiler`;
//! this crate speaks the protocol, tracks open buffers, and maps compiler results
//! to `lsp-types`. `doge lsp` calls [`run_stdio`].
//!
//! This crate is an internal component of the `doge` CLI
//! ([`dogelang`](https://crates.io/crates/dogelang)), published only so `cargo install dogelang`
//! can build it. It has no stable API: anything may change in any release.

use std::error::Error;
use std::path::Path;
use std::sync::Arc;

use doge_compiler::{DependencyMap, Diagnostic};
use lsp_server::{Connection, ErrorCode, Response};
use lsp_types::{
    CodeActionKind, CodeActionOptions, CodeActionProviderCapability, CompletionOptions,
    HoverProviderCapability, InitializeParams, InitializeResult, OneOf, RenameOptions,
    ServerCapabilities, ServerInfo, TextDocumentSyncCapability, TextDocumentSyncKind,
    WorkDoneProgressOptions,
};

mod analysis;
mod convert;
mod deps;
mod features;
mod guard;
mod server;
#[cfg(test)]
mod tests;

use convert::Encoding;

/// Protocol/transport failures for the editor's log. Doge program errors are
/// diagnostics and never surface as an `Err`.
pub type ServerError = Box<dyn Error + Send + Sync>;

/// How a session ended. The LSP spec has the server exit with 0 only when
/// `shutdown` came before `exit`; a client that went away sent neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    AfterShutdown,
    WithoutShutdown,
}

/// What resolving a project's dependencies from disk found.
pub enum Resolution {
    Ready(DependencyMap),
    /// A git dependency has no checkout in the cache yet: fetch it.
    NotFetched,
    Failed(Diagnostic),
}

/// How the server resolves a project's dependencies: `doge lsp` passes the
/// resolution `doge build` uses (the `doge.lock` pins and the shared cache).
pub trait Dependencies: Send + Sync {
    /// Resolve the project at `root` from what is already on disk; never fetches.
    fn resolve(&self, root: &Path) -> Resolution;
    /// Fetch what [`Dependencies::resolve`] found missing, then resolve. Runs on
    /// a background thread, so it may take as long as the network does.
    fn fetch(&self, root: &Path) -> Result<DependencyMap, Diagnostic>;
}

/// Run the language server over stdin/stdout until the client shuts it down.
pub fn run_stdio(dependencies: Arc<dyn Dependencies>) -> Result<Ending, ServerError> {
    let (connection, io_threads) = Connection::stdio();
    let ending = serve(&connection, dependencies)?;
    // Drop the connection (and its sending half) before joining, so the writer
    // thread sees the channel close and exits instead of blocking the join.
    drop(connection);
    io_threads.join()?;
    Ok(ending)
}

/// The whole session on `connection`: the `initialize` handshake, then the
/// message loop until `exit`.
fn serve(
    connection: &Connection,
    dependencies: Arc<dyn Dependencies>,
) -> Result<Ending, ServerError> {
    let (id, params) = connection.initialize_start()?;
    let params: InitializeParams = match serde_json::from_value(params) {
        Ok(params) => params,
        Err(err) => {
            let response = Response::new_err(
                id,
                ErrorCode::InvalidParams as i32,
                format!("doge-lsp could not read the initialize parameters: {err}"),
            );
            connection.sender.send(response.into())?;
            return Err(err.into());
        }
    };
    let encoding = Encoding::negotiate(
        params
            .capabilities
            .general
            .as_ref()
            .and_then(|general| general.position_encodings.as_deref()),
    );
    let code_actions = params
        .capabilities
        .text_document
        .as_ref()
        .and_then(|text| text.code_action.as_ref())
        .is_some_and(|actions| actions.code_action_literal_support.is_some());
    let result = InitializeResult {
        capabilities: server_capabilities(encoding, code_actions),
        server_info: Some(ServerInfo {
            name: "doge".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
        }),
    };
    connection.initialize_finish(id, serde_json::to_value(result)?)?;
    server::Server::new(connection, &params, encoding, dependencies).run()
}

/// What the server answers. Its quick fixes are edits, which only a client that
/// takes code action literals can receive, so only such a client is offered them.
fn server_capabilities(encoding: Encoding, code_actions: bool) -> ServerCapabilities {
    ServerCapabilities {
        position_encoding: Some(encoding.kind()),
        text_document_sync: Some(TextDocumentSyncCapability::Kind(
            TextDocumentSyncKind::INCREMENTAL,
        )),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec![".".to_string()]),
            ..Default::default()
        }),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        definition_provider: Some(OneOf::Left(true)),
        references_provider: Some(OneOf::Left(true)),
        document_highlight_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        rename_provider: Some(OneOf::Right(RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: WorkDoneProgressOptions::default(),
        })),
        code_action_provider: code_actions.then(|| {
            CodeActionProviderCapability::Options(CodeActionOptions {
                code_action_kinds: Some(vec![CodeActionKind::QUICKFIX]),
                ..Default::default()
            })
        }),
        ..Default::default()
    }
}
