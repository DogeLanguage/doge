//! Path dependencies resolve from disk; git dependencies go through the caller's
//! `git_dir` closure, so this crate stays free of network and cache concerns.
//! Packages are keyed by canonical root directory so a file's owning package (and
//! thus which dependencies it can see) is unambiguous.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::diagnostics::{codes, line_span, split_source_lines, Code, Diagnostic};
use crate::manifest::{self, Dependency, DependencySource, GitRev, Manifest, MANIFEST_NAME};
use crate::token::Span;

/// Every package in a resolved project, by canonical package-root directory. The
/// loader finds a file's owning package by walking its canonical ancestors to the
/// nearest directory present here.
#[derive(Debug, Clone, Default)]
pub struct DependencyMap {
    packages: HashMap<PathBuf, ResolvedPackage>,
}

/// One package of a resolved project.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedPackage {
    /// The aliases the package declares → the canonical entry `.doge` file each binds.
    pub aliases: HashMap<String, PathBuf>,
    /// Reached only through a git dependency (directly, or as a path dependency of a
    /// git package): its files' warnings are not shown, as cargo caps the lints of a
    /// dependency that is not local. Errors in it still are.
    pub from_git: bool,
    /// What its files' paths start with in a runtime error report (and so in a
    /// built binary): nothing for the project itself, `<name>-<version>` for a
    /// dependency, so no build machine's directories show.
    pub shown_as: String,
}

impl DependencyMap {
    pub fn new() -> DependencyMap {
        DependencyMap::default()
    }

    pub fn insert(&mut self, root: PathBuf, package: ResolvedPackage) {
        self.packages.insert(root, package);
    }

    /// The package whose canonical root is `root`.
    pub fn package(&self, root: &Path) -> Option<&ResolvedPackage> {
        self.packages.get(root)
    }

    /// The root of the package that owns the canonical directory `home`: the
    /// nearest ancestor (or `home` itself) in the map. `None` outside every
    /// package (a bare script with no project).
    pub(crate) fn owner_root(&self, home: &Path) -> Option<PathBuf> {
        home.ancestors()
            .find(|candidate| self.packages.contains_key(*candidate))
            .map(Path::to_path_buf)
    }
}

/// Why a `git_dir` closure could not provide a git dependency, reported at the
/// dependency's line in `doge.toml` under `code`. A plain `String` converts as
/// an unresolved dependency with a hint to fetch with `doge bark`.
pub struct FetchError {
    pub code: Code,
    pub message: String,
    pub hint: String,
}

impl From<String> for FetchError {
    fn from(message: String) -> FetchError {
        FetchError {
            code: codes::DEPENDENCY_UNRESOLVED,
            message,
            hint: "run doge bark to fetch dependencies".to_string(),
        }
    }
}

/// The nearest ancestor of `start` (inclusive) that holds a `doge.toml`, or
/// `None` when `start` is not inside any project.
pub fn discover_root(start: &Path) -> Option<PathBuf> {
    let canonical = std::fs::canonicalize(start);
    let mut current = Some(canonical.as_deref().unwrap_or(start));
    while let Some(dir) = current {
        if dir.join(MANIFEST_NAME).is_file() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

pub fn read_manifest(root: &Path) -> Result<Manifest, Diagnostic> {
    let path = root.join(MANIFEST_NAME);
    let source = std::fs::read_to_string(&path).map_err(|err| {
        let (cause, fix) = crate::diagnostics::read_problem(&path, &err);
        let fix = match err.kind() {
            std::io::ErrorKind::NotFound => "every project has a doge.toml at its root",
            _ => fix,
        };
        Diagnostic::new(
            codes::MANIFEST_INVALID,
            path.to_string_lossy(),
            Span::default(),
            "",
            format!("doge could not read the manifest: {cause}"),
        )
        .with_hint(fix)
    })?;
    manifest::parse(&path.to_string_lossy(), &source)
}

/// Resolve `root`'s dependency graph into a [`DependencyMap`]. `git_dir` turns a
/// git source into a local package directory (fetching or reading a cache); a
/// path dependency is resolved relative to the package declaring it.
pub fn resolve_project<F, E>(root: &Path, git_dir: &mut F) -> Result<DependencyMap, Diagnostic>
where
    F: FnMut(&str, &GitRev) -> Result<PathBuf, E>,
    E: Into<FetchError>,
{
    let mut graph = Graph::default();
    let root_manifest = read_manifest(root)?;
    let root = resolve_package(root, &root_manifest, &mut graph, git_dir)?;
    Ok(graph.into_map(&root))
}

/// The packages found so far, with the path-dependency edges between them.
#[derive(Default)]
struct Graph {
    packages: HashMap<PathBuf, HashMap<String, PathBuf>>,
    /// Each package's `<name>-<version>`, by canonical root.
    labels: HashMap<PathBuf, String>,
    /// `(declaring package, path dependency)`, both canonical roots.
    path_edges: Vec<(PathBuf, PathBuf)>,
}

impl Graph {
    /// The map, every package marked `from_git` unless a chain of path
    /// dependencies leads to it from `root`.
    fn into_map(self, root: &Path) -> DependencyMap {
        let mut local = vec![root.to_path_buf()];
        let mut next = 0;
        while let Some(package) = local.get(next).cloned() {
            next += 1;
            for (from, to) in &self.path_edges {
                if *from == package && !local.contains(to) {
                    local.push(to.clone());
                }
            }
        }
        let mut labels = self.labels;
        let packages = self
            .packages
            .into_iter()
            .map(|(package, aliases)| {
                let from_git = !local.contains(&package);
                let label = labels.remove(&package).unwrap_or_default();
                let shown_as = if package == root {
                    String::new()
                } else {
                    label
                };
                let resolved = ResolvedPackage {
                    aliases,
                    from_git,
                    shown_as,
                };
                (package, resolved)
            })
            .collect();
        DependencyMap { packages }
    }
}

/// Resolve one package's dependencies into `graph` and recurse into each, giving
/// the package's canonical root. `manifest` is the already-parsed manifest for `pkg`.
fn resolve_package<F, E>(
    pkg: &Path,
    manifest: &Manifest,
    graph: &mut Graph,
    git_dir: &mut F,
) -> Result<PathBuf, Diagnostic>
where
    F: FnMut(&str, &GitRev) -> Result<PathBuf, E>,
    E: Into<FetchError>,
{
    let canon = std::fs::canonicalize(pkg).map_err(|err| {
        let (cause, fix) = crate::diagnostics::io_problem(&err);
        Diagnostic::new(
            codes::DEPENDENCY_UNRESOLVED,
            pkg.to_string_lossy(),
            Span::default(),
            "",
            format!("doge could not open the project directory: {cause}"),
        )
        .with_hint(fix)
    })?;
    // Reserve the slot before recursing so a dependency cycle terminates instead
    // of looping; the real entry map replaces it once the deps are resolved.
    graph.packages.insert(canon.clone(), HashMap::new());
    let label = format!("{}-{}", manifest.name, manifest.version);
    graph.labels.insert(canon.clone(), label);

    let manifest_path = pkg.join(MANIFEST_NAME).to_string_lossy().into_owned();
    let mut aliases = HashMap::new();

    for dep in &manifest.dependencies {
        let dep_dir = dep_directory(pkg, &manifest_path, dep, git_dir)?;
        let dep_manifest = read_dep_manifest(&dep_dir, &manifest_path, dep)?;
        let entry = dep_dir.join(&dep_manifest.entry);
        let entry_canon = std::fs::canonicalize(&entry).map_err(|_| {
            resolve_diag(
                &manifest_path,
                dep,
                &format!(
                    "the {} package has no entry file {}",
                    dep.alias, dep_manifest.entry
                ),
                "check the dependency's [package] entry",
            )
        })?;
        aliases.insert(dep.alias.clone(), entry_canon);

        if let Ok(dep_canon) = std::fs::canonicalize(&dep_dir) {
            if matches!(dep.source, DependencySource::Path(_)) {
                graph.path_edges.push((canon.clone(), dep_canon.clone()));
            }
            if !graph.packages.contains_key(&dep_canon) {
                resolve_package(&dep_dir, &dep_manifest, graph, git_dir)?;
            }
        }
    }

    graph.packages.insert(canon.clone(), aliases);
    Ok(canon)
}

/// The local directory for one dependency: a path source resolved against the
/// declaring package, or a git source handed to `git_dir`.
fn dep_directory<F, E>(
    pkg: &Path,
    manifest_path: &str,
    dep: &Dependency,
    git_dir: &mut F,
) -> Result<PathBuf, Diagnostic>
where
    F: FnMut(&str, &GitRev) -> Result<PathBuf, E>,
    E: Into<FetchError>,
{
    match &dep.source {
        DependencySource::Path(rel) => Ok(pkg.join(rel)),
        DependencySource::Git { url, rev } => git_dir(url, rev).map_err(|failure| {
            let failure = failure.into();
            manifest_diag(
                failure.code,
                manifest_path,
                Some(dep.line),
                &failure.message,
                &failure.hint,
            )
        }),
    }
}

/// Read a dependency package's own manifest, reporting the failure against the
/// line that declared it in the parent manifest.
fn read_dep_manifest(
    dep_dir: &Path,
    manifest_path: &str,
    dep: &Dependency,
) -> Result<Manifest, Diagnostic> {
    let path = dep_dir.join(MANIFEST_NAME);
    let source = std::fs::read_to_string(&path).map_err(|_| {
        resolve_diag(
            manifest_path,
            dep,
            &format!("doge found no package at {}", dep_dir.display()),
            "a dependency is a directory with its own doge.toml",
        )
    })?;
    manifest::parse(&path.to_string_lossy(), &source)
}

fn resolve_diag(manifest_path: &str, dep: &Dependency, message: &str, hint: &str) -> Diagnostic {
    manifest_diag(
        codes::DEPENDENCY_UNRESOLVED,
        manifest_path,
        Some(dep.line),
        message,
        hint,
    )
}

/// A diagnostic at `line` of the `doge.toml` at `manifest_path` (a dependency's
/// declaration, the `entry` key), or on the whole file without one.
fn manifest_diag(
    code: Code,
    manifest_path: &str,
    line: Option<u32>,
    message: &str,
    hint: &str,
) -> Diagnostic {
    let source = std::fs::read_to_string(manifest_path).unwrap_or_default();
    let diag = match line {
        Some(line) => Diagnostic::at(
            code,
            manifest_path,
            &split_source_lines(&source),
            line_span(&source, line),
            message,
        ),
        None => Diagnostic::new(code, manifest_path, Span::default(), "", message),
    };
    diag.with_hint(hint)
}

/// The project's entry script, `[package].entry` under `root`, or E0701 at the
/// `entry` line (on the whole manifest for the default) when nothing is there.
pub fn entry_script(root: &Path, manifest: &Manifest) -> Result<PathBuf, Diagnostic> {
    let entry = root.join(&manifest.entry);
    if entry.exists() {
        return Ok(entry);
    }
    let hint = match manifest.entry_line {
        Some(_) => format!(
            "fix [package].entry, which is relative to the project root, or create {}",
            manifest.entry
        ),
        None => format!(
            "create {}, or set entry = \"…\" under [package]",
            manifest.entry
        ),
    };
    Err(manifest_diag(
        codes::MANIFEST_INVALID,
        &root.join(MANIFEST_NAME).to_string_lossy(),
        manifest.entry_line,
        &format!("the project's entry {} does not exist", manifest.entry),
        &hint,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!("doge-projtest-{tag}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            TempDir(dir)
        }
        fn write(&self, name: &str, contents: &str) {
            let path = self.0.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("create fixture dir");
            }
            std::fs::write(&path, contents).expect("write fixture");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn canon(path: &Path) -> PathBuf {
        std::fs::canonicalize(path).expect("path should exist")
    }

    fn package<'m>(map: &'m DependencyMap, root: &Path) -> &'m ResolvedPackage {
        map.package(&canon(root)).expect("a resolved package")
    }

    #[test]
    fn resolves_a_transitive_path_dependency_graph() {
        let dir = TempDir::new("path-graph");
        dir.write("util/doge.toml", "[package]\nname = \"util\"\n");
        dir.write(
            "util/main.doge",
            "such id much n:\n    return n\nwow\nwow\n",
        );
        dir.write(
            "greet/doge.toml",
            "[package]\nname = \"greet\"\n\n[dependencies]\nutil = { path = \"../util\" }\n",
        );
        dir.write(
            "greet/main.doge",
            "so util\nsuch hi:\n    return 1\nwow\nwow\n",
        );
        dir.write(
            "app/doge.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\ngreet = { path = \"../greet\" }\n",
        );
        dir.write("app/main.doge", "so greet\nbark greet.hi()\nwow\n");

        let app = dir.0.join("app");
        let map = resolve_project(&app, &mut |_, _| -> Result<PathBuf, String> {
            unreachable!("no git deps here")
        })
        .expect("should resolve");

        assert_eq!(
            package(&map, &app).aliases["greet"],
            canon(&dir.0.join("greet/main.doge"))
        );
        assert_eq!(
            package(&map, &dir.0.join("greet")).aliases["util"],
            canon(&dir.0.join("util/main.doge"))
        );
        let util = package(&map, &dir.0.join("util"));
        assert!(util.aliases.is_empty());
        assert!(!util.from_git, "path dependencies of the project are local");
    }

    #[test]
    fn a_git_dependency_is_resolved_through_the_closure() {
        let dir = TempDir::new("git-closure");
        // The "fetched" git package, prepared on disk by the closure.
        dir.write("vendor/cool/doge.toml", "[package]\nname = \"cool\"\n");
        dir.write("vendor/cool/main.doge", "such f:\n    return 1\nwow\nwow\n");
        dir.write(
            "app/doge.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\ncool = { git = \"https://example.com/cool.git\", tag = \"v1\" }\n",
        );
        dir.write("app/main.doge", "so cool\nbark cool.f()\nwow\n");

        let vendor = dir.0.join("vendor/cool");
        let mut calls = 0;
        let map = resolve_project(&dir.0.join("app"), &mut |url, rev| {
            calls += 1;
            assert_eq!(url, "https://example.com/cool.git");
            assert_eq!(rev.as_ref_name(), Some("v1"));
            Ok::<_, String>(vendor.clone())
        })
        .expect("should resolve");

        assert_eq!(calls, 1, "the git closure runs once for the git dep");
        let app = package(&map, &dir.0.join("app"));
        assert_eq!(app.aliases["cool"], canon(&vendor.join("main.doge")));
        assert!(!app.from_git);
        assert!(package(&map, &vendor).from_git);
    }

    #[test]
    fn a_path_dependency_of_a_git_package_is_from_git_unless_the_project_also_uses_it() {
        let dir = TempDir::new("git-origin");
        dir.write(
            "vendor/cool/doge.toml",
            "[package]\nname = \"cool\"\n\n[dependencies]\ninner = { path = \"inner\" }\nshared = { path = \"../../shared\" }\n",
        );
        dir.write("vendor/cool/main.doge", "so inner\nso shared\nwow\n");
        dir.write(
            "vendor/cool/inner/doge.toml",
            "[package]\nname = \"inner\"\n",
        );
        dir.write("vendor/cool/inner/main.doge", "wow\n");
        dir.write("shared/doge.toml", "[package]\nname = \"shared\"\n");
        dir.write("shared/main.doge", "wow\n");
        dir.write(
            "app/doge.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\ncool = { git = \"https://example.com/cool.git\", tag = \"v1\" }\nshared = { path = \"../shared\" }\n",
        );
        dir.write("app/main.doge", "so cool\nso shared\nwow\n");

        let vendor = dir.0.join("vendor/cool");
        let map = resolve_project(&dir.0.join("app"), &mut |_, _| {
            Ok::<_, String>(vendor.clone())
        })
        .expect("should resolve");

        assert!(package(&map, &vendor).from_git);
        assert!(package(&map, &vendor.join("inner")).from_git);
        assert!(!package(&map, &dir.0.join("shared")).from_git);
        assert!(!package(&map, &dir.0.join("app")).from_git);
    }

    #[test]
    fn discover_root_finds_the_project_from_a_relative_path() {
        let dir = TempDir::new("relative-root");
        dir.write("doge.toml", "[package]\nname = \"proj\"\n");
        dir.write("lib/x.doge", "such f:\n    return 1\nwow\nwow\n");
        let root = canon(&dir.0);

        let original = std::env::current_dir().expect("read cwd");
        std::env::set_current_dir(&dir.0).expect("enter project");
        let from_subdir = discover_root(Path::new("lib"));
        let from_cwd = discover_root(Path::new("."));
        std::env::set_current_dir(&original).expect("restore cwd");

        assert_eq!(from_subdir.as_deref(), Some(root.as_path()));
        assert_eq!(from_cwd.as_deref(), Some(root.as_path()));
    }

    #[test]
    fn a_missing_path_dependency_is_reported() {
        let dir = TempDir::new("path-missing");
        dir.write(
            "app/doge.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\ngone = { path = \"../gone\" }\n",
        );
        dir.write("app/main.doge", "so gone\nwow\n");

        let err = resolve_project(&dir.0.join("app"), &mut |_, _| -> Result<PathBuf, String> {
            unreachable!()
        })
        .expect_err("a missing path dep should fail");
        assert_eq!(err.code, codes::DEPENDENCY_UNRESOLVED);
        assert!(err.message.contains("no package"));
    }

    #[test]
    fn a_missing_manifest_reads_in_plain_words() {
        let dir = TempDir::new("no-manifest");
        let err = read_manifest(&dir.0).expect_err("there is no doge.toml");
        assert_eq!(
            err.message,
            "doge could not read the manifest: it does not exist"
        );
        assert_eq!(
            err.hint.as_deref(),
            Some("every project has a doge.toml at its root")
        );
    }
}
