//! A bare `so <name>` resolves against the stdlib table first, then a declared
//! dependency or the sibling `<name>.doge`. A string-path import names a file
//! relative to the importer and binds its stem. Dedup and cycle detection key on
//! canonical paths, so one file reached by two routes loads once and different
//! files may share a stem.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(super) use crate::ast::{imported_name, Script, Stmt};
pub(super) use crate::diagnostics::{Diagnostic, Diagnostics};
pub(super) use crate::project::DependencyMap;
pub(super) use crate::resolve::FileNames;
pub(super) use crate::stdlib::{self, Module};
pub(super) use crate::token::Span;

mod diag;
mod loader;
use diag::*;
use loader::Loader;

#[cfg(test)]
mod tests;

pub struct Program {
    pub files: Vec<ProgramFile>,
    /// Module file ids in dependency order (a module before anything that
    /// imports it), so their constants can be initialized in a valid order. The
    /// entry is not listed: its constants initialize inline with its own
    /// top-level statements.
    pub init_order: Vec<u32>,
}

impl Program {
    /// The program of `files`, every name in them resolved
    /// ([`crate::FileNames`]): the only way a program is built.
    pub(crate) fn resolved(files: Vec<ProgramFile>, init_order: Vec<u32>) -> Program {
        let mut program = Program { files, init_order };
        crate::resolve::resolve_program(&mut program);
        program
    }
}

/// One source file in the program, with its parsed script and resolved imports.
pub struct ProgramFile {
    pub file_id: u32,
    pub is_entry: bool,
    /// Part of a package fetched from git ([`crate::ResolvedPackage::from_git`]):
    /// [`crate::check_program`] reports its errors but not its warnings.
    pub from_git: bool,
    /// The module name (a user module's import name, or the entry's file stem).
    pub name: String,
    /// Where the file was read from, as compile diagnostics name it.
    pub path: String,
    /// The path a runtime error report and `err.file` name, in both engines: its
    /// path inside its package (a dependency's under `<name>-<version>`), or
    /// [`ProgramFile::path`] outside every package, so a built binary carries no
    /// directory of the machine that built it.
    pub shown_path: String,
    pub source: String,
    pub script: Script,
    /// What resolving the script's names found.
    pub names: FileNames,
    /// Imported stdlib modules: `(local name, table entry)`.
    pub stdlib_imports: Vec<(String, &'static Module)>,
    /// Imported user modules: `(local name, target file id)`.
    pub user_imports: Vec<(String, u32)>,
}

/// Load the entry script and every module it imports into a [`Program`],
/// resolving `so <name>` against the stdlib and sibling files only (no project
/// dependencies).
pub fn load_program(entry_path: &str, entry_source: &str) -> Result<Program, Diagnostics> {
    load_program_with_deps(entry_path, entry_source, DependencyMap::new())
}

/// Load a program, resolving bare imports against `deps` (a project's resolved
/// dependency graph) in addition to the stdlib and sibling files. Every file
/// that can be reached is read and parsed even when another one fails, so `Err`
/// holds every syntax and import error, each in its own file.
pub fn load_program_with_deps(
    entry_path: &str,
    entry_source: &str,
    deps: DependencyMap,
) -> Result<Program, Diagnostics> {
    load_program_with_overlay(entry_path, entry_source, deps, &HashMap::new())
}

/// Load a program like [`load_program_with_deps`], but read a module from
/// `overlay` (keyed by canonical path) when it is there instead of from disk: an
/// editor's unsaved buffers.
pub fn load_program_with_overlay(
    entry_path: &str,
    entry_source: &str,
    deps: DependencyMap,
    overlay: &HashMap<PathBuf, String>,
) -> Result<Program, Diagnostics> {
    let (entry_script, diags) = crate::parser::parse_recovering(entry_path, entry_source);
    load_from(
        &Importer::file(entry_path, entry_source),
        entry_script,
        diags,
        deps,
        overlay,
    )
}

fn load_from(
    entry: &Importer,
    entry_script: Script,
    diags: Diagnostics,
    deps: DependencyMap,
    overlay: &HashMap<PathBuf, String>,
) -> Result<Program, Diagnostics> {
    let mut loader = Loader::new(entry.path, deps, diags, overlay);
    let (stdlib_imports, user_imports) = loader.resolve_imports(entry, &entry_script);
    if loader.diags.has_errors() {
        let file_ids = loader.file_ids;
        let mut diags = loader.diags;
        diags.sort(|path| file_ids.get(path).map_or(usize::MAX, |&id| id as usize));
        return Err(diags);
    }

    let entry = ProgramFile {
        file_id: 0,
        is_entry: true,
        from_git: false,
        name: file_stem(entry.path),
        path: entry.path.to_string(),
        shown_path: loader.entry_shown_path(entry.path),
        source: entry.source.to_string(),
        script: entry_script,
        names: FileNames::default(),
        stdlib_imports,
        user_imports,
    };

    // `modules` is in completion (dependency) order with ids assigned in
    // discovery order; place each at its file_id so `files[i].file_id == i`.
    let init_order = loader.modules.iter().map(|m| m.file_id).collect();
    let mut slots: Vec<Option<ProgramFile>> = (0..=loader.modules.len()).map(|_| None).collect();
    slots[0] = Some(entry);
    for module in loader.modules {
        let id = module.file_id as usize;
        slots[id] = Some(module);
    }
    let files = slots
        .into_iter()
        .map(|s| s.expect("compiler bug: unfilled program file slot"))
        .collect();

    Ok(Program::resolved(files, init_order))
}

/// Load the user modules a REPL snippet imports, resolving its `so` lines as a
/// script in `dir` would (an empty `dir` is the working directory). The
/// program's entry holds only those `so` lines, so [`crate::check_program`]
/// checks the modules and not the snippet, which is checked against its session
/// with [`crate::check_snippet`] instead. `path` and `source` are the snippet's,
/// for diagnostics.
pub fn load_snippet_modules(
    dir: &Path,
    path: &str,
    source: &str,
    script: &Script,
    deps: DependencyMap,
) -> Result<Program, Diagnostics> {
    let imports = Script {
        stmts: script
            .stmts
            .iter()
            .filter(|stmt| matches!(stmt, Stmt::Import { .. }))
            .cloned()
            .collect(),
    };
    let home = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let importer = Importer {
        path,
        source,
        dir: Some(dir),
        home: std::fs::canonicalize(home).ok(),
    };
    load_from(
        &importer,
        imports,
        Diagnostics::new(),
        deps,
        &HashMap::new(),
    )
}

/// Load the modules `imports` (import statements of the file at `path`) bring
/// in, reading unsaved buffers from `overlay`: what completion needs to list a
/// module's members while the rest of the file is mid-edit.
pub(crate) fn load_imports(
    path: &str,
    source: &str,
    imports: Script,
    deps: DependencyMap,
    overlay: &HashMap<PathBuf, String>,
) -> Result<Program, Diagnostics> {
    load_from(
        &Importer::file(path, source),
        imports,
        Diagnostics::new(),
        deps,
        overlay,
    )
}

/// The names a bare `so <name>` in the file at `path` can import besides the
/// stdlib: the `.doge` files beside it and its project's dependencies, sorted.
pub(crate) fn importable_names(path: &str, deps: &DependencyMap) -> Vec<String> {
    let importer = Importer::file(path, "");
    let own = file_stem(path);
    let dir = importer.dir.filter(|dir| !dir.as_os_str().is_empty());
    let siblings = std::fs::read_dir(dir.unwrap_or(Path::new(".")))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|file| file.extension().is_some_and(|ext| ext == "doge") && file.is_file())
        .map(|file| file_stem(&file.to_string_lossy()));
    let aliases = importer
        .home
        .as_deref()
        .and_then(|home| deps.package(&deps.owner_root(home)?))
        .into_iter()
        .flat_map(|package| package.aliases.keys().cloned());
    let mut names: Vec<String> = siblings
        .chain(aliases)
        .filter(|name| {
            *name != own
                && crate::parser::is_ident(name)
                && crate::keywords::lookup(name).is_none()
                && crate::stdlib::module(name).is_none()
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Build a one-file [`Program`] from an already-parsed script, resolving imports
/// against the stdlib only. Used by the single-file `generate`/`check` APIs and
/// the codegen unit tests, where no user modules are on disk to load.
pub fn single_file_program(
    path: &str,
    source: &str,
    script: Script,
) -> Result<Program, Diagnostics> {
    let mut stdlib_imports = Vec::new();
    let mut diags = Diagnostics::new();
    for stmt in &script.stmts {
        if let Stmt::Import {
            module,
            path: import_path,
            alias,
            span,
        } = stmt
        {
            // Single-file mode has no loader, so only stdlib imports resolve.
            let named = imported_name(module, alias.as_ref());
            match (import_path, stdlib::module(named)) {
                (None, Some(m)) => stdlib_imports.push((module.clone(), m)),
                _ => diags.push(unknown_stdlib_module(path, source, named, *span)),
            }
        }
    }
    if diags.has_errors() {
        return Err(diags);
    }
    let entry = ProgramFile {
        file_id: 0,
        is_entry: true,
        from_git: false,
        name: file_stem(path),
        path: path.to_string(),
        shown_path: path.to_string(),
        source: source.to_string(),
        script,
        names: FileNames::default(),
        stdlib_imports,
        user_imports: Vec::new(),
    };
    Ok(Program::resolved(vec![entry], Vec::new()))
}

/// A file whose `so` lines are being resolved: where diagnostics point, the
/// directory its imports are relative to, and the canonical directory its
/// project dependencies are looked up from.
struct Importer<'a> {
    path: &'a str,
    source: &'a str,
    dir: Option<&'a Path>,
    home: Option<PathBuf>,
}

impl<'a> Importer<'a> {
    fn file(path: &'a str, source: &'a str) -> Importer<'a> {
        Importer {
            path,
            source,
            dir: Path::new(path).parent(),
            home: std::fs::canonicalize(path)
                .ok()
                .and_then(|canon| canon.parent().map(Path::to_path_buf)),
        }
    }
}

fn module_path(dir: Option<&Path>, name: &str) -> PathBuf {
    let file = format!("{name}.doge");
    match dir {
        Some(dir) => dir.join(file),
        None => PathBuf::from(file),
    }
}

/// The file a string-path import `so "raw"` targets, relative to the importing
/// file's directory. `raw` is validated by the parser (relative, `/`-separated).
fn path_import_path(dir: Option<&Path>, raw: &str) -> PathBuf {
    match dir {
        Some(dir) => dir.join(raw),
        None => PathBuf::from(raw),
    }
}

/// A file's identity for dedup and cycle detection: its canonical path when it
/// resolves, else the path as given (so identity is still stable enough to work
/// with before the file is confirmed to exist).
fn canonical_key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn module_file_exists(dir: Option<&Path>, name: &str) -> bool {
    module_path(dir, name).is_file()
}

fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string()
}
