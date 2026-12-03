//! Each project's dependency graph, resolved once and kept until `doge.toml` or
//! `doge.lock` changes. A git dependency missing from the cache is fetched on a
//! background thread, as `doge build` would fetch it; until it lands, files of
//! that project wait rather than show a false "unknown module".

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use doge_compiler::{DependencyMap, Diagnostic};

use crate::{Dependencies, Resolution};

enum State {
    Ready(DependencyMap),
    Failed(Diagnostic),
    Fetching,
}

pub struct Projects {
    provider: Arc<dyn Dependencies>,
    states: HashMap<PathBuf, State>,
    /// Roots whose fetch should start once the current message is handled.
    pub to_fetch: Vec<PathBuf>,
}

impl Projects {
    pub fn new(provider: Arc<dyn Dependencies>) -> Projects {
        Projects {
            provider,
            states: HashMap::new(),
            to_fetch: Vec::new(),
        }
    }

    pub fn provider(&self) -> Arc<dyn Dependencies> {
        Arc::clone(&self.provider)
    }

    /// The dependencies of the project at `root`, or `None` while they are
    /// being fetched.
    pub fn get(&mut self, root: &Path) -> Option<Result<DependencyMap, Diagnostic>> {
        if !self.states.contains_key(root) {
            let state = match self.provider.resolve(root) {
                Resolution::Ready(deps) => State::Ready(deps),
                Resolution::Failed(diag) => State::Failed(diag),
                Resolution::NotFetched => {
                    self.to_fetch.push(root.to_path_buf());
                    State::Fetching
                }
            };
            self.states.insert(root.to_path_buf(), state);
        }
        match self.states.get(root)? {
            State::Ready(deps) => Some(Ok(deps.clone())),
            State::Failed(diag) => Some(Err(diag.clone())),
            State::Fetching => None,
        }
    }

    pub fn fetched(&mut self, root: PathBuf, result: Result<DependencyMap, Diagnostic>) {
        let state = match result {
            Ok(deps) => State::Ready(deps),
            Err(diag) => State::Failed(diag),
        };
        self.states.insert(root, state);
    }

    /// Resolve every project again on next use: a manifest or lock changed.
    /// A fetch still running keeps its place and reports when it lands.
    pub fn forget(&mut self) {
        self.states
            .retain(|_, state| matches!(state, State::Fetching));
    }
}
