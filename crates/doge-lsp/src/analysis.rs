//! Loading an open file's whole program (its imports read from open buffers
//! first, then disk) and publishing every diagnostic it reports on the file it
//! belongs to. Each open file contributes what its own program reports; a
//! file's published list is the union of the contributions that cover it.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use doge_compiler::{Completion, DependencyMap, Diagnostic, Diagnostics, Program, Surroundings};
use lsp_server::{Message, Notification};
use lsp_types::{PublishDiagnosticsParams, Url};

use crate::convert::{to_lsp_diagnostic, LineIndex};
use crate::server::State;

/// What one open file's program reported, kept so a later change can withdraw it.
#[derive(Default)]
pub struct Contribution {
    /// Every file the program read, so a change to any of them re-checks it.
    pub covers: HashSet<PathBuf>,
    pub diagnostics: HashMap<Url, Vec<lsp_types::Diagnostic>>,
}

/// A loaded program, or why there is none.
pub enum Loaded {
    Program(Program),
    Failed(Diagnostics),
    /// The project's dependencies are still being fetched.
    Waiting,
}

/// The path a document's imports resolve from; the raw URI for a non-file one.
pub fn document_path(uri: &Url) -> String {
    uri.to_file_path()
        .ok()
        .and_then(|path| path.to_str().map(str::to_string))
        .unwrap_or_else(|| uri.to_string())
}

/// `path` with `.` and `..` resolved by text, so an import reached through
/// `../lib` names the same URI the editor uses for that file.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(component);
                }
            }
            other => out.push(other),
        }
    }
    out
}

impl State {
    /// The open buffers by canonical path, for the loader to read instead of disk.
    fn overlay(&self) -> HashMap<PathBuf, String> {
        self.docs
            .iter()
            .filter_map(|(uri, doc)| {
                let path = std::fs::canonicalize(uri.to_file_path().ok()?).ok()?;
                Some((path, doc.text.clone()))
            })
            .collect()
    }

    /// The dependencies of the project around `path` (none outside a project), or
    /// why its program cannot load yet.
    fn dependencies(&mut self, path: &str) -> Result<DependencyMap, Loaded> {
        let start = Path::new(path).parent().unwrap_or(Path::new("."));
        match doge_compiler::discover_root(start) {
            Some(root) => match self.projects.get(&root) {
                Some(Ok(deps)) => Ok(deps),
                Some(Err(diag)) => Err(Loaded::Failed(Diagnostics::from(diag))),
                None => Err(Loaded::Waiting),
            },
            None => Ok(DependencyMap::default()),
        }
    }

    /// The completions at 1-based (`line`, `col`) in `text`, the file at `path`,
    /// with the modules and dependencies it can import.
    pub fn complete(&mut self, path: &str, text: &str, line: u32, col: u32) -> Vec<Completion> {
        let deps = self.dependencies(path).unwrap_or_default();
        let overlay = self.overlay();
        let around = Surroundings {
            deps: &deps,
            overlay: &overlay,
        };
        doge_compiler::complete_in_project(path, text, line, col, &around)
    }

    /// The program whose entry is the file at `path` holding `text`.
    pub fn load(&mut self, path: &str, text: &str) -> Loaded {
        let deps = match self.dependencies(path) {
            Ok(deps) => deps,
            Err(loaded) => return loaded,
        };
        match doge_compiler::load_program_with_overlay(path, text, deps, &self.overlay()) {
            Ok(program) => Loaded::Program(program),
            Err(diags) => Loaded::Failed(diags),
        }
    }

    /// The URI the editor knows the file at `path` by: an open buffer's own, so
    /// its spelling matches, else one built from the path.
    pub fn uri_for(&self, path: &str) -> Option<Url> {
        let path = normalize(Path::new(path));
        self.docs
            .keys()
            .find(|uri| normalize(Path::new(&document_path(uri))) == path)
            .cloned()
            .or_else(|| Url::from_file_path(&path).ok())
    }

    /// The text of the file at `path`: from `program`, an open buffer, or disk.
    fn text_of(&self, path: &str, program: Option<&Program>) -> String {
        if let Some(file) = program.and_then(|p| p.files.iter().find(|f| f.path == path)) {
            return file.source.clone();
        }
        self.uri_for(path)
            .and_then(|uri| self.docs.get(&uri).map(|doc| doc.text.clone()))
            .or_else(|| std::fs::read_to_string(path).ok())
            .unwrap_or_default()
    }

    /// Check the open file `uri` and republish what changed.
    pub fn diagnose(&mut self, uri: &Url) {
        let Some(text) = self.docs.get(uri).map(|doc| doc.text.clone()) else {
            return;
        };
        let path = document_path(uri);
        let (program, diagnostics) = match self.load(&path, &text) {
            Loaded::Waiting => return,
            Loaded::Failed(diags) => (None, diags),
            Loaded::Program(program) => {
                let diagnostics = doge_compiler::check_program(&program);
                (Some(program), diagnostics)
            }
        };
        let mut contribution = Contribution::default();
        contribution.covers.insert(normalize(Path::new(&path)));
        contribution.diagnostics.insert(uri.clone(), Vec::new());
        if let Some(program) = &program {
            contribution
                .covers
                .extend(program.files.iter().map(|f| normalize(Path::new(&f.path))));
        } else if let Some(old) = self.contributions.get(uri) {
            contribution.covers.extend(old.covers.iter().cloned());
        }
        self.contribute(&mut contribution, &diagnostics, program.as_ref());
        let old = self.contributions.insert(uri.clone(), contribution);
        self.republish_after(old);
    }

    fn contribute(
        &self,
        contribution: &mut Contribution,
        diagnostics: &[Diagnostic],
        program: Option<&Program>,
    ) {
        for diag in diagnostics {
            let Some(target) = self.uri_for(&diag.path) else {
                continue;
            };
            let text = self.text_of(&diag.path, program);
            let index = LineIndex::new(&text, self.encoding);
            let version = self.docs.get(&target).map(|doc| doc.version);
            contribution
                .diagnostics
                .entry(target.clone())
                .or_default()
                .push(to_lsp_diagnostic(&target, &index, diag, version));
            contribution.covers.insert(normalize(Path::new(&diag.path)));
        }
    }

    /// Republish every file the replaced contribution `old` or any current one
    /// named, so a fixed problem disappears from its file.
    pub fn republish_after(&mut self, old: Option<Contribution>) {
        let mut targets: HashSet<Url> = old
            .map(|old| old.diagnostics.into_keys().collect())
            .unwrap_or_default();
        for contribution in self.contributions.values() {
            targets.extend(contribution.diagnostics.keys().cloned());
        }
        for target in targets {
            self.publish(target);
        }
    }

    fn publish(&mut self, uri: Url) {
        let mut diagnostics: Vec<lsp_types::Diagnostic> = Vec::new();
        for contribution in self.contributions.values() {
            for diag in contribution.diagnostics.get(&uri).into_iter().flatten() {
                if !diagnostics.contains(diag) {
                    diagnostics.push(diag.clone());
                }
            }
        }
        if self.published.get(&uri) == Some(&diagnostics) {
            return;
        }
        self.published.insert(uri.clone(), diagnostics.clone());
        let params = PublishDiagnosticsParams {
            version: self.docs.get(&uri).map(|doc| doc.version),
            uri,
            diagnostics,
        };
        self.send(Message::Notification(Notification::new(
            "textDocument/publishDiagnostics".to_string(),
            params,
        )));
    }

    /// Check again every open file whose program read `path`.
    pub fn diagnose_dependents(&mut self, path: &Path) {
        let path = normalize(path);
        let dependents: Vec<Url> = self
            .contributions
            .iter()
            .filter(|(_, c)| c.covers.contains(&path))
            .map(|(uri, _)| uri.clone())
            .collect();
        for uri in dependents {
            self.diagnose(&uri);
        }
    }

    /// Check every open file again.
    pub fn diagnose_all(&mut self) {
        let open: Vec<Url> = self.docs.keys().cloned().collect();
        for uri in open {
            self.diagnose(&uri);
        }
    }

    /// Every `.doge` file in the workspace folders, hidden and build
    /// directories skipped, plus every open one.
    pub fn workspace_files(&self) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = Vec::new();
        let mut pending: Vec<PathBuf> = self.roots.clone();
        while let Some(dir) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir()
                    && !name.starts_with('.')
                    && name != "target"
                    && name != "node_modules"
                {
                    pending.push(entry.path());
                } else if kind.is_file() && name.ends_with(".doge") {
                    found.push(normalize(&entry.path()));
                }
            }
        }
        for uri in self.docs.keys() {
            found.push(normalize(Path::new(&document_path(uri))));
        }
        found.sort();
        found.dedup();
        found
    }

    /// The text of a workspace file: its open buffer, else disk.
    pub fn file_text(&self, path: &Path) -> Option<String> {
        let uri = Url::from_file_path(path).ok()?;
        match self.docs.get(&uri) {
            Some(doc) => Some(doc.text.clone()),
            None => std::fs::read_to_string(path).ok(),
        }
    }
}
