//! The compiler resolves path dependencies itself; this module supplies what the
//! compiler crate deliberately leaves out: fetching git dependencies into the
//! cache and pinning them in `doge.lock`. A pinned commit is always what gets
//! checked out; a revision is resolved again only when it has no pin or under
//! `doge update`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use doge_compiler::{
    codes, DependencyMap, DependencySource, Diagnostic, Diagnostics, FetchError, GitRev, Span,
};

use crate::git::{self, Repo};
use crate::lockfile::{Lock, LOCK_NAME};
use crate::{cache, paths};

const NO_PROJECT: &str = "\
very project. much missing.

  doge found no doge.toml here or in any parent directory.

such fix: ";

const LOCKED_FIX: &str = "run doge update (or build without --locked), then commit doge.lock";

/// Set by `--locked`: any change `doge.lock` would need is an error instead.
static LOCKED: AtomicBool = AtomicBool::new(false);

pub fn require_locked() {
    LOCKED.store(true, Ordering::Relaxed);
}

/// Why a script could not be loaded: diagnostics located in a manifest, the
/// lock, a dependency, or the script, or a plain report.
pub enum Problem {
    Diagnostics(Diagnostics),
    Report(String),
}

impl From<Diagnostic> for Problem {
    fn from(diag: Diagnostic) -> Problem {
        Problem::Diagnostics(diag.into())
    }
}

impl From<Diagnostics> for Problem {
    fn from(diags: Diagnostics) -> Problem {
        Problem::Diagnostics(diags)
    }
}

impl From<String> for Problem {
    fn from(report: String) -> Problem {
        Problem::Report(report)
    }
}

pub struct Located {
    pub entry: PathBuf,
    /// Empty for a bare script with no project.
    pub deps: DependencyMap,
    pub package_name: Option<String>,
}

/// Which pins `doge update` replaces with a fresh resolution.
enum Refresh {
    Nothing,
    All,
    One { url: String, spec: String },
}

/// An explicit path is the entry, and any enclosing `doge.toml` supplies its
/// dependencies; without one, the nearest project's `[package].entry` is used.
pub fn locate<P: AsRef<Path> + ?Sized>(explicit: Option<&P>) -> Result<Located, Problem> {
    match explicit.map(AsRef::as_ref) {
        Some(path) => {
            let start = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let entry = paths::display_path(path);
            match doge_compiler::discover_root(&start) {
                Some(root) => resolve_at(&root, Some(entry), &Refresh::Nothing).map(|(l, _)| l),
                None => Ok(Located {
                    entry,
                    deps: DependencyMap::new(),
                    package_name: None,
                }),
            }
        }
        None => {
            let root = current_root("run doge new <name>, or pass a script path")?;
            doge_compiler::entry_script(&root, &doge_compiler::read_manifest(&root)?)?;
            resolve_at(&root, None, &Refresh::Nothing).map(|(located, _)| located)
        }
    }
}

/// A script read from stdin, named `name`: the project around the current
/// directory, if any, supplies its dependencies.
pub fn locate_stdin(name: &str) -> Result<Located, Problem> {
    let entry = PathBuf::from(name);
    let root = std::env::current_dir()
        .ok()
        .and_then(|cwd| doge_compiler::discover_root(&cwd));
    match root {
        Some(root) => resolve_at(&root, Some(entry), &Refresh::Nothing).map(|(located, _)| located),
        None => Ok(Located {
            entry,
            deps: DependencyMap::new(),
            package_name: None,
        }),
    }
}

/// The project around the current directory; without one, a report ending in `fix`.
fn current_root(fix: &str) -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|err| {
        format!(
            "very lost. much confuse.\n\n  doge could not read the current directory: {}\n\n\
             such fix: cd into a directory that exists, then run it again",
            doge_runtime::os_problem(&err)
        )
    })?;
    doge_compiler::discover_root(&cwd).ok_or_else(|| format!("{NO_PROJECT}{fix}"))
}

/// `doge update [alias]`: resolves every git dependency of the current project
/// again (or the one the root `doge.toml` names `alias`) and rewrites `doge.lock`.
pub fn update(alias: Option<&str>) -> Result<(), Problem> {
    let root =
        current_root("cd into the project whose doge.lock to update, then run doge update again")?;
    let refresh = match alias {
        None => Refresh::All,
        Some(alias) => {
            let manifest = doge_compiler::read_manifest(&root)?;
            let dep = manifest
                .dependencies
                .iter()
                .find(|dep| dep.alias == alias)
                .ok_or_else(|| {
                    format!(
                        "very update. much confuse.\n\n  doge.toml declares no dependency named {alias}.\n\n\
                         such fix: run doge update with one of the names under [dependencies]"
                    )
                })?;
            match &dep.source {
                DependencySource::Git { url, rev } => Refresh::One {
                    url: url.clone(),
                    spec: spec_name(rev).to_string(),
                },
                DependencySource::Path(_) => {
                    return Err(format!(
                        "very update. much confuse.\n\n  {alias} is a path dependency, so doge.lock has nothing to update for it.\n\n\
                         such fix: name a git dependency, or run doge update for all of them"
                    )
                    .into())
                }
            }
        }
    };
    let (_, changes) = resolve_at(&root, None, &refresh)?;
    if changes.is_empty() {
        println!("such update: doge.lock is already current");
    }
    for change in changes {
        println!("{change}");
    }
    Ok(())
}

/// Without an explicit entry, the manifest's `[package].entry` is used. Also
/// returns one line per pin that changed.
fn resolve_at(
    root: &Path,
    explicit_entry: Option<PathBuf>,
    refresh: &Refresh,
) -> Result<(Located, Vec<String>), Problem> {
    let manifest = doge_compiler::read_manifest(root)?;
    let entry = explicit_entry.unwrap_or_else(|| paths::display_path(&root.join(&manifest.entry)));
    let locked = LOCKED.load(Ordering::Relaxed);
    let mut session = Session::new(root, refresh, locked, false);
    let before = session.lock.clone();
    let deps = doge_compiler::resolve_project(root, &mut |url: &str, rev: &GitRev| {
        session.ensure(url, rev)
    })?;

    let pruned = session.lock.prune(&session.used);
    if locked {
        if let Some(stale) = pruned.first() {
            let lock = paths::display_path(&root.join(LOCK_NAME));
            let message = format!(
                "doge.lock pins {} ({}), which the project does not use, and --locked forbids removing it",
                stale.url, stale.spec
            );
            let diag = Diagnostic::new(
                codes::LOCK_STALE,
                lock.to_string_lossy(),
                Span::default(),
                "",
                message,
            );
            return Err(diag.with_hint(LOCKED_FIX).into());
        }
    }
    if !session.lock.same_pins(&before) {
        session.lock.save(root)?;
    }
    Ok((
        Located {
            entry,
            deps,
            package_name: Some(manifest.name),
        },
        session.changes,
    ))
}

/// The state of one dependency resolution: the lock being brought up to date and
/// every pin the manifest graph still reaches.
struct Session<'a> {
    deps_dir: Option<PathBuf>,
    lock: Lock,
    used: BTreeSet<(String, String)>,
    locked: bool,
    /// The language server resolving as the user types: never touch the network,
    /// and note a checkout the cache lacks instead.
    offline: bool,
    missing: bool,
    refresh: &'a Refresh,
    changes: Vec<String>,
}

impl<'a> Session<'a> {
    fn new(root: &Path, refresh: &'a Refresh, locked: bool, offline: bool) -> Session<'a> {
        Session {
            deps_dir: None,
            lock: Lock::load(root),
            used: BTreeSet::new(),
            locked,
            offline,
            missing: false,
            refresh,
            changes: Vec::new(),
        }
    }

    /// The checkout of the pinned commit, or of a fresh resolution when there is no
    /// pin (or `doge update` asked for one).
    fn ensure(&mut self, url: &str, rev: &GitRev) -> Result<PathBuf, FetchError> {
        let spec = spec_name(rev);
        self.used.insert((url.to_string(), spec.to_string()));
        let refresh = match self.refresh {
            Refresh::Nothing => false,
            Refresh::All => true,
            Refresh::One { url: u, spec: s } => u == url && s == spec,
        };
        let pinned = self.lock.get(url, spec).map(str::to_string);
        if pinned.is_none() && self.locked {
            return Err(FetchError {
                code: codes::LOCK_STALE,
                message: format!(
                    "doge.lock has no commit for {url} ({spec}), and --locked forbids adding one"
                ),
                hint: LOCKED_FIX.to_string(),
            });
        }
        if let Some(sha) = pinned.as_deref().filter(|_| !refresh) {
            let cached = self.repo_dir(url)?.join(sha);
            if cached.is_dir() {
                return Ok(cached);
            }
        }
        if self.offline {
            self.missing = true;
            return Err(FetchError {
                code: codes::DEPENDENCY_UNRESOLVED,
                message: format!("{url} ({spec}) is not fetched yet"),
                hint: "doge fetches it in the background".to_string(),
            });
        }
        if !git::available() {
            return Err(git::missing());
        }
        let repo = Repo {
            url,
            base: self.repo_dir(url)?,
        };
        let sha = match pinned.as_deref().filter(|_| !refresh) {
            Some(sha) => sha.to_string(),
            None => {
                let sha = repo.resolve(rev)?;
                self.record(url, spec, pinned.as_deref(), &sha);
                sha
            }
        };
        repo.checkout(&sha)?.ok_or_else(|| FetchError {
            code: codes::LOCK_STALE,
            message: format!(
                "doge.lock pins {url} at {sha}, but the repository does not have that commit"
            ),
            hint: format!("run doge update to pin a commit that exists, then commit {LOCK_NAME}"),
        })
    }

    fn record(&mut self, url: &str, spec: &str, old: Option<&str>, new: &str) {
        self.lock.set(url, spec, new);
        let short = |sha: &str| sha.chars().take(12).collect::<String>();
        match old {
            Some(old) if old == new => {}
            Some(old) => self.changes.push(format!(
                "such update: {url} ({spec}) {} -> {}",
                short(old),
                short(new)
            )),
            None => self
                .changes
                .push(format!("such lock: {url} ({spec}) at {}", short(new))),
        }
    }

    fn repo_dir(&mut self, url: &str) -> Result<PathBuf, FetchError> {
        let deps_dir = match &self.deps_dir {
            Some(dir) => dir.clone(),
            None => {
                let dir = cache::deps_root().map_err(|rendered| FetchError {
                    code: codes::DEPENDENCY_CACHE_UNAVAILABLE,
                    message: rendered
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                        .nth(1)
                        .unwrap_or("doge could not prepare its cache")
                        .to_string(),
                    hint: "set DOGE_CACHE_DIR to a writable directory".to_string(),
                })?;
                self.deps_dir = Some(dir.clone());
                dir
            }
        };
        Ok(deps_dir
            .join("git")
            .join(crate::fnv::fnv1a_hex(url.as_bytes())))
    }
}

/// The lock's key for a revision: the ref name, or `default`.
fn spec_name(rev: &GitRev) -> &str {
    rev.as_ref_name().unwrap_or("default")
}

/// The language server's dependency resolution: the pins and cache `doge build`
/// uses. A resolve never touches the network; a fetch then does what a build
/// would, `doge.lock` included.
pub struct EditorDependencies;

impl doge_lsp::Dependencies for EditorDependencies {
    fn resolve(&self, root: &Path) -> doge_lsp::Resolution {
        let mut session = Session::new(root, &Refresh::Nothing, false, true);
        let resolved = doge_compiler::resolve_project(root, &mut |url: &str, rev: &GitRev| {
            session.ensure(url, rev)
        });
        match resolved {
            Ok(deps) => doge_lsp::Resolution::Ready(deps),
            Err(_) if session.missing => doge_lsp::Resolution::NotFetched,
            Err(diag) => doge_lsp::Resolution::Failed(diag),
        }
    }

    fn fetch(&self, root: &Path) -> Result<DependencyMap, doge_compiler::Diagnostic> {
        let mut session = Session::new(root, &Refresh::Nothing, false, false);
        let before = session.lock.clone();
        let deps = doge_compiler::resolve_project(root, &mut |url: &str, rev: &GitRev| {
            session.ensure(url, rev)
        })?;
        session.lock.prune(&session.used);
        if !session.lock.same_pins(&before) {
            session.lock.save(root).map_err(|message| {
                doge_compiler::Diagnostic::new(
                    codes::DEPENDENCY_CACHE_UNWRITABLE,
                    root.join(LOCK_NAME).to_string_lossy(),
                    Default::default(),
                    "",
                    message,
                )
            })?;
        }
        Ok(deps)
    }
}
