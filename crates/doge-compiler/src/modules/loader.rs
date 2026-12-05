//! The loader's walk: each file's `so` lines resolved to stdlib modules, project
//! dependencies, or user files, each user file read, parsed, and walked in turn.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::*;

/// A file's resolved imports: `(stdlib name → entry, user name → file id)`.
type ResolvedImports = (Vec<(String, &'static Module)>, Vec<(String, u32)>);

pub(super) struct Loader<'a> {
    overlay: &'a HashMap<PathBuf, String>,
    /// Loaded modules in completion (dependency) order.
    pub(super) modules: Vec<ProgramFile>,
    /// Canonical module path → file id, so a file reached twice loads once even
    /// when the two routes spell its path differently.
    by_path: HashMap<PathBuf, u32>,
    /// Module file ids in dependency order (completion order).
    init_order: Vec<u32>,
    /// Modules on the current DFS path, for cycle detection.
    active: Vec<ActiveModule>,
    /// Next module file id to hand out (the entry is always 0).
    next_id: u32,
    /// The entry file's canonical path, so a module importing the entry back is
    /// caught (the entry is not a module: it has loose top-level statements).
    entry_key: PathBuf,
    /// The project's resolved dependency graph, keyed by canonical package root.
    /// Empty for a bare script with no `doge.toml`.
    deps: DependencyMap,
    /// Every error found so far, in any file.
    pub(super) diags: Diagnostics,
    /// Each file's id by the path its diagnostics carry, to order them by file.
    pub(super) file_ids: HashMap<String, u32>,
}

/// What one import of a file loads, to catch a module imported twice.
#[derive(PartialEq)]
enum Imported {
    Stdlib(&'static str),
    User(u32),
}

/// A module currently being loaded on the DFS path: its binding name (for a
/// readable cycle message) and its canonical path (the identity we match on).
struct ActiveModule {
    name: String,
    key: PathBuf,
}

impl<'a> Loader<'a> {
    pub(super) fn new(
        entry_path: &str,
        deps: DependencyMap,
        diags: Diagnostics,
        overlay: &'a HashMap<PathBuf, String>,
    ) -> Loader<'a> {
        Loader {
            overlay,
            modules: Vec::new(),
            by_path: HashMap::new(),
            init_order: Vec::new(),
            active: Vec::new(),
            next_id: 1,
            entry_key: canonical_key(Path::new(entry_path)),
            deps,
            diags,
            file_ids: HashMap::from([(entry_path.to_string(), 0)]),
        }
    }
}

impl Loader<'_> {
    /// Resolve one file's `so` imports, loading any user modules it names, and
    /// return its `(stdlib imports, user imports)`. An import that fails is
    /// recorded and left out.
    pub(super) fn resolve_imports(
        &mut self,
        importer: &Importer,
        script: &Script,
    ) -> ResolvedImports {
        let (importer_path, importer_source, dir) = (importer.path, importer.source, importer.dir);
        let mut stdlib_imports = Vec::new();
        let mut user_imports = Vec::new();

        let mut seen: Vec<(Imported, &str, Span)> = Vec::new();

        for stmt in &script.stmts {
            let Stmt::Import {
                module: bound,
                path,
                alias,
                span,
            } = stmt
            else {
                continue;
            };
            let module = imported_name(bound, alias.as_ref());
            // A second import of one name is the checker's duplicate-name error, and
            // the first binding stands, so later checks read that one.
            let rebound = seen.iter().any(|(_, first, _)| *first == bound.as_str());

            // A stdlib module's name binds only that module: an alias may not take
            // one, and neither may a path import's stem.
            if stdlib::module(bound).is_some() && (alias.is_some() || path.is_some()) {
                let diag = match (alias, path) {
                    (Some(alias), _) => {
                        alias_reserved_diag(importer_path, importer_source, bound, alias.span)
                    }
                    (None, _) => shadow_diag(
                        importer_path,
                        importer_source,
                        bound,
                        path.as_deref(),
                        *span,
                    ),
                };
                self.diags.push(diag);
                continue;
            }

            let imported = match path {
                None => match stdlib::module(module) {
                    Some(entry) => {
                        if !rebound {
                            stdlib_imports.push((bound.clone(), entry));
                        }
                        Some(Imported::Stdlib(entry.name))
                    }
                    None => None,
                },
                Some(_) => None,
            };
            let imported = match imported {
                Some(imported) => imported,
                None => {
                    let target = match path {
                        Some(raw) => path_import_path(dir, raw),
                        None => match self.dep_entry(importer.home.as_deref(), module) {
                            // A bare, non-stdlib name may name a declared dependency. If a
                            // sibling file of the same name also exists, the import is
                            // ambiguous, so it is an error rather than resolved silently.
                            Some(entry) => {
                                if module_file_exists(dir, module) {
                                    self.diags.push(dep_conflict_diag(
                                        importer_path,
                                        importer_source,
                                        module,
                                        *span,
                                    ));
                                    continue;
                                }
                                entry
                            }
                            None => module_path(dir, module),
                        },
                    };
                    match self.resolve_user_module(
                        importer_path,
                        importer_source,
                        module,
                        path.as_deref(),
                        &target,
                        *span,
                    ) {
                        Ok(target_id) => {
                            if !rebound {
                                user_imports.push((bound.clone(), target_id));
                            }
                            Imported::User(target_id)
                        }
                        Err(diag) => {
                            self.diags.push(diag);
                            continue;
                        }
                    }
                }
            };
            // The same name twice is the checker's duplicate-name error.
            if let Some((_, first, at)) = seen
                .iter()
                .find(|(other, first, _)| *other == imported && *first != bound.as_str())
            {
                self.diags.push(import_twice_diag(
                    importer_path,
                    importer_source,
                    (module, first),
                    at.line,
                    *span,
                ));
            }
            seen.push((imported, bound, *span));
        }

        (stdlib_imports, user_imports)
    }

    /// The entry file a bare `so <alias>` binds when `alias` is a dependency of
    /// the package owning the importer's directory `home`, or `None` when it
    /// names no dependency.
    fn dep_entry(&self, home: Option<&Path>, alias: &str) -> Option<PathBuf> {
        let pkg = self.owning_package(home?)?;
        self.deps.package(&pkg)?.aliases.get(alias).cloned()
    }

    /// Whether the file at canonical path `key` belongs to a package that came
    /// from git, so its warnings stay hidden.
    fn is_from_git(&self, key: &Path) -> bool {
        key.parent()
            .and_then(|home| self.owning_package(home))
            .and_then(|pkg| self.deps.package(&pkg))
            .is_some_and(|package| package.from_git)
    }

    /// The path a runtime error report shows for the file at canonical `key`:
    /// relative to its package's root under the package's
    /// [`crate::ResolvedPackage::shown_as`], or `given` outside every package.
    pub(super) fn shown_path(&self, key: &Path, given: &str) -> String {
        let owner = key.parent().and_then(|home| self.owning_package(home));
        let Some((package, inside)) = owner
            .as_deref()
            .and_then(|root| Some((self.deps.package(root)?, key.strip_prefix(root).ok()?)))
        else {
            return given.to_string();
        };
        let mut parts: Vec<String> = inside
            .iter()
            .map(|part| part.to_string_lossy().into_owned())
            .collect();
        if !package.shown_as.is_empty() {
            parts.insert(0, package.shown_as.clone());
        }
        parts.join("/")
    }

    /// The entry's [`Loader::shown_path`].
    pub(super) fn entry_shown_path(&self, given: &str) -> String {
        self.shown_path(&self.entry_key, given)
    }

    /// The canonical root of the package that owns the canonical directory `home`:
    /// the nearest ancestor (or `home` itself) present in the dependency map.
    /// `None` outside every resolved package (e.g. a bare script with no project).
    fn owning_package(&self, home: &Path) -> Option<PathBuf> {
        home.ancestors()
            .find(|candidate| self.deps.package(candidate).is_some())
            .map(Path::to_path_buf)
    }

    /// Resolve one user-module import to a file id: canonicalize its path (which
    /// also detects a missing file), reject a self-import of the entry, check the
    /// active DFS path for a cycle, reuse an already-loaded file, or load it.
    fn resolve_user_module(
        &mut self,
        importer_path: &str,
        importer_source: &str,
        name: &str,
        raw_path: Option<&str>,
        target: &Path,
        span: Span,
    ) -> Result<u32, Diagnostic> {
        let key = match std::fs::canonicalize(target) {
            Ok(key) => key,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(match raw_path {
                    Some(raw) => {
                        missing_path_module_diag(importer_path, importer_source, raw, target, span)
                    }
                    None => missing_module_diag(importer_path, importer_source, name, span),
                });
            }
            Err(err) => {
                return Err(read_error_diag(
                    importer_path,
                    importer_source,
                    name,
                    target,
                    &err,
                    span,
                ))
            }
        };

        if key == self.entry_key {
            return Err(entry_import_diag(importer_path, importer_source, span));
        }

        if self.active.iter().any(|m| m.key == key) {
            let chain: Vec<String> = self.active.iter().map(|m| m.name.clone()).collect();
            return Err(cycle_diag(
                importer_path,
                importer_source,
                &chain,
                name,
                span,
            ));
        }

        if let Some(id) = self.by_path.get(&key) {
            return Ok(*id);
        }

        self.load_module(name, target, key, importer_path, importer_source, span)
    }

    /// Read, parse, and recursively resolve a user module at `target` (already
    /// canonicalized to `key`). Returns the new file id.
    fn load_module(
        &mut self,
        name: &str,
        target: &Path,
        key: PathBuf,
        importer_path: &str,
        importer_source: &str,
        span: Span,
    ) -> Result<u32, Diagnostic> {
        let read = match self.overlay.get(&key) {
            Some(text) => Ok(text.clone()),
            None => std::fs::read_to_string(target),
        };
        let source = match read {
            Ok(source) => source,
            Err(err) => {
                return Err(read_error_diag(
                    importer_path,
                    importer_source,
                    name,
                    target,
                    &err,
                    span,
                ))
            }
        };

        let path_str = target.to_string_lossy().into_owned();
        let shown_path = self.shown_path(&key, &path_str);
        let (script, diags) = crate::parser::parse_recovering(&path_str, &source);
        self.diags.extend(diags);

        let file_id = self.next_id;
        self.next_id += 1;
        let from_git = self.is_from_git(&key);
        self.by_path.insert(key.clone(), file_id);
        self.file_ids.insert(path_str.clone(), file_id);

        self.active.push(ActiveModule {
            name: name.to_string(),
            key,
        });
        let (stdlib_imports, user_imports) =
            self.resolve_imports(&Importer::file(&path_str, &source), &script);
        self.active.pop();

        self.modules.push(ProgramFile {
            file_id,
            is_entry: false,
            from_git,
            name: name.to_string(),
            path: path_str,
            shown_path,
            source,
            script,
            names: FileNames::default(),
            stdlib_imports,
            user_imports,
        });
        self.init_order.push(file_id);
        Ok(file_id)
    }
}
