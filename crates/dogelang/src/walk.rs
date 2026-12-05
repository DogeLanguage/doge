//! Finding the `.doge` files that `doge check`, `fmt`, and `test` work on, and the
//! directory they default to.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::style;

/// Build output, never source.
const BUILD_DIR: &str = "target";
/// What every script's name ends with.
pub const DOGE_EXT: &str = ".doge";
const EMPTY_HEADLINE: &str = "very folder. much empty. (warning)";

/// The files a command's path operands name.
pub struct Collected {
    /// Each file once, in the order the operands name them.
    pub files: Vec<PathBuf>,
    /// A path could not be read, which was reported.
    pub failed: bool,
    /// The directories given that hold no wanted file.
    pub empty: Vec<PathBuf>,
}

/// A file named as it is, a directory searched for the files `wanted` accepts
/// ([`files_under`]), and the project, else `.`, when no path is given.
pub fn collect(roots: Vec<PathBuf>, wanted: &dyn Fn(&str) -> bool) -> Collected {
    let roots = if roots.is_empty() {
        vec![default_root()]
    } else {
        roots
    };
    let mut collected = Collected {
        files: Vec::new(),
        failed: false,
        empty: Vec::new(),
    };
    for root in roots {
        match std::fs::metadata(&root) {
            Ok(meta) if meta.is_dir() => match files_under(&root, wanted) {
                Ok(found) if found.is_empty() => collected.empty.push(root),
                Ok(found) => collected.files.extend(found),
                Err(report) => {
                    style::eprint_report(&report);
                    collected.failed = true;
                }
            },
            Ok(_) => collected.files.push(root),
            Err(err) => {
                style::eprint_report(&crate::unreadable(&root, &err));
                collected.failed = true;
            }
        }
    }
    let mut seen = BTreeSet::new();
    collected
        .files
        .retain(|file| seen.insert(std::fs::canonicalize(file).unwrap_or_else(|_| file.clone())));
    collected
}

/// Warns on stderr, without failing, about each directory given that holds no
/// `.doge` file: the path is likely a mistake.
pub fn warn_empty(empty: &[PathBuf]) {
    for dir in empty {
        let shown = shown(dir);
        style::eprint_warning(&format!(
            "{EMPTY_HEADLINE}\n\n  doge found no {DOGE_EXT} files in {}\n\n\
             such fix: check the path; hidden directories and target/ are skipped",
            shown.display()
        ));
    }
}

/// Every file under `dir` whose name `wanted` accepts, in path order. Hidden
/// entries (a name starting with `.`), `target/` directories, and symbolic links
/// to directories are skipped, so a link cycle can never loop.
pub fn files_under(dir: &Path, wanted: &dyn Fn(&str) -> bool) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    visit(dir, wanted, &mut found)?;
    found.sort();
    Ok(found)
}

fn visit(
    dir: &Path,
    wanted: &dyn Fn(&str) -> bool,
    found: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let unreadable = |err: std::io::Error| {
        format!(
            "very folder. much locked.\n\n  doge cannot read the directory {}: {}\n\n\
             such fix: check its permissions, or name the files to use",
            shown(dir).display(),
            doge_runtime::os_problem(&err)
        )
    };
    for entry in std::fs::read_dir(dir).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let is_dir = if kind.is_symlink() {
            match std::fs::metadata(&path) {
                Ok(target) if target.is_dir() => continue,
                Ok(_) => false,
                Err(_) => continue,
            }
        } else {
            kind.is_dir()
        };
        if is_dir {
            if name != BUILD_DIR {
                visit(&path, wanted, found)?;
            }
        } else if wanted(name) {
            found.push(path);
        }
    }
    Ok(())
}

/// The root of the project around the current directory, else the current
/// directory: where `doge fmt` and `doge test` look when given no path. A root
/// above the current directory stays absolute, so each file found is shown
/// from the current directory as [`shown`] makes it.
pub fn default_root() -> PathBuf {
    std::env::current_dir()
        .ok()
        .and_then(|cwd| doge_compiler::discover_root(&cwd))
        .map(|root| match shown(&root) {
            above if above.starts_with("..") => root,
            below => below,
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `path` relative to the current directory, without a leading `./`: below it,
/// or up through `..` when the two share a directory below the root.
pub fn shown(path: &Path) -> PathBuf {
    let cwd = std::env::current_dir().ok();
    let canonical_cwd = cwd.as_ref().and_then(|cwd| std::fs::canonicalize(cwd).ok());
    let climbed = canonical_cwd.as_deref().and_then(|cwd| climb(path, cwd));
    let relative = [cwd, canonical_cwd]
        .into_iter()
        .flatten()
        .find_map(|cwd| path.strip_prefix(cwd).ok().map(Path::to_path_buf))
        .or(climbed)
        .unwrap_or_else(|| path.to_path_buf());
    let relative = relative
        .strip_prefix(".")
        .unwrap_or(&relative)
        .to_path_buf();
    if relative.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        relative
    }
}

/// Absolute `path` from directory `cwd` through `..`, when they share more
/// than the root.
fn climb(path: &Path, cwd: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let shared = path
        .components()
        .zip(cwd.components())
        .take_while(|(a, b)| a == b)
        .count();
    let root = path
        .components()
        .take_while(|c| !matches!(c, std::path::Component::Normal(_)))
        .count();
    if shared <= root {
        return None;
    }
    let ups = cwd.components().count() - shared;
    let mut relative: PathBuf = std::iter::repeat_n("..", ups).collect();
    relative.extend(path.components().skip(shared));
    Some(relative)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("doge-walk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("parent dir");
        std::fs::write(path, "wow\n").expect("write a file");
    }

    #[test]
    fn hidden_entries_and_build_output_are_skipped() {
        let dir = scratch("skip");
        for file in [
            "a.doge",
            "sub/b.doge",
            ".hidden/c.doge",
            "target/d.doge",
            ".e.doge",
            "f.txt",
        ] {
            touch(&dir.join(file));
        }
        let found = files_under(&dir, &|name| name.ends_with(".doge")).expect("walk");
        let found: Vec<PathBuf> = found
            .iter()
            .map(|path| path.strip_prefix(&dir).expect("under dir").to_path_buf())
            .collect();
        assert_eq!(
            found,
            vec![PathBuf::from("a.doge"), PathBuf::from("sub/b.doge")]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_directory_is_never_followed() {
        let dir = scratch("loop");
        touch(&dir.join("sub/a.doge"));
        std::os::unix::fs::symlink(&dir, dir.join("sub/back")).expect("make a link cycle");
        std::os::unix::fs::symlink(dir.join("sub/a.doge"), dir.join("linked.doge"))
            .expect("link a file");
        let found = files_under(&dir, &|name| name.ends_with(".doge")).expect("walk");
        assert_eq!(found, vec![dir.join("linked.doge"), dir.join("sub/a.doge")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shown_paths_drop_the_current_directory() {
        let cwd = std::env::current_dir().expect("cwd");
        assert_eq!(shown(&cwd.join("x/y.doge")), PathBuf::from("x/y.doge"));
        assert_eq!(shown(Path::new("./a.doge")), PathBuf::from("a.doge"));
        assert_eq!(shown(&cwd), PathBuf::from("."));
        let root = cwd.ancestors().last().expect("a path has a root");
        assert_eq!(
            climb(&root.join("a/b/t.doge"), &root.join("a/b/c/d")),
            Some(PathBuf::from("../../t.doge"))
        );
        assert_eq!(climb(&root.join("x/t.doge"), &root.join("a/b")), None);
        assert_eq!(climb(Path::new("t.doge"), &root.join("a")), None);
    }
}
