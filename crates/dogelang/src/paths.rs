//! How a script path is shown: in error reports, and in the generated program, so
//! one script in the current directory reached as `x.doge`, `./x.doge`, or
//! `../here/x.doge` is one program (and one cache entry).

use std::path::{Component, Path, PathBuf};

/// The canonical path relative to the current directory when it lies inside it;
/// otherwise the path as given, so no directory the user did not type shows (a
/// missing path is then reported as missing).
pub fn display_path(path: &Path) -> PathBuf {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return path.to_path_buf();
    };
    let canonical = without_verbatim_prefix(canonical);
    std::env::current_dir()
        .ok()
        .and_then(|cwd| std::fs::canonicalize(cwd).ok())
        .map(without_verbatim_prefix)
        .and_then(|cwd| canonical.strip_prefix(&cwd).ok().map(Path::to_path_buf))
        .filter(|relative| relative.components().next().is_some())
        .unwrap_or_else(|| path.to_path_buf())
}

/// Windows canonical paths start with `\\?\`; a plain drive path reads better
/// without it.
fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

/// Whether `name` is a single plain file name, so joining it to a directory can
/// never leave that directory.
pub fn is_plain_file_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
        && !name.contains(['/', '\\'])
}

/// Whether `a` and `b` are one existing file, through any links or spelling.
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(first), Ok(second)) => same_identity(a, &first, b, &second),
        _ => false,
    }
}

#[cfg(unix)]
fn same_identity(_: &Path, a: &std::fs::Metadata, _: &Path, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_identity(a: &Path, _: &std::fs::Metadata, b: &Path, _: &std::fs::Metadata) -> bool {
    matches!(
        (std::fs::canonicalize(a), std::fs::canonicalize(b)),
        (Ok(a), Ok(b)) if a == b
    )
}

/// The report for a file `doge` could not `verb` (`write`, `remove`), with the
/// operating system's reason and the fix for it.
pub fn file_problem(verb: &str, path: &Path, err: &std::io::Error) -> String {
    use std::io::ErrorKind;
    let (headline, fix) = match err.kind() {
        ErrorKind::NotFound => (
            "very folder. much missing.",
            "create the missing directory first, or pick another path",
        ),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => (
            "very file. much locked.",
            "change its permissions so you may write there, or pick another path",
        ),
        ErrorKind::IsADirectory => (
            "very folder. much confuse.",
            "move that directory out of the way, or pick another path",
        ),
        ErrorKind::NotADirectory => (
            "very folder. much confuse.",
            "a part of the path is a file, not a directory: fix the path",
        ),
        ErrorKind::StorageFull => (
            "very disk. much full.",
            "free some disk space, then try again",
        ),
        ErrorKind::ResourceBusy | ErrorKind::ExecutableFileBusy => (
            "very file. much busy.",
            "stop whatever is using it, then try again",
        ),
        _ => (
            "very disk. much sad.",
            "check the path and its permissions, then try again",
        ),
    };
    format!(
        "{headline}\n\n  doge could not {verb} {}: {}\n\nsuch fix: {fix}",
        path.display(),
        doge_runtime::os_problem(err)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_of_one_script_shows_the_same_path() {
        let cwd = std::env::current_dir().expect("cwd");
        let manifest = Path::new("Cargo.toml");
        let shown = display_path(manifest);
        assert_eq!(shown, PathBuf::from("Cargo.toml"));
        assert_eq!(display_path(Path::new("./Cargo.toml")), shown);
        assert_eq!(display_path(Path::new("src/../Cargo.toml")), shown);
        assert_eq!(display_path(&cwd.join("Cargo.toml")), shown);
        let parent_name = cwd.file_name().expect("cwd has a name");
        assert_eq!(
            display_path(&Path::new("..").join(parent_name).join("Cargo.toml")),
            shown
        );
    }

    #[test]
    fn a_path_outside_the_current_directory_is_kept_as_given() {
        let outside = Path::new("..").join("..").join("Cargo.toml");
        assert_eq!(display_path(&outside), outside);
    }

    #[test]
    fn a_missing_path_is_kept_as_given() {
        assert_eq!(
            display_path(Path::new("./no/such.doge")),
            PathBuf::from("./no/such.doge")
        );
    }

    #[test]
    fn a_verbatim_drive_prefix_is_dropped() {
        assert_eq!(
            without_verbatim_prefix(PathBuf::from(r"\\?\C:\x\y.doge")),
            PathBuf::from(r"C:\x\y.doge")
        );
        assert_eq!(
            without_verbatim_prefix(PathBuf::from(r"\\?\UNC\server\share")),
            PathBuf::from(r"\\?\UNC\server\share")
        );
    }

    #[test]
    fn only_a_single_plain_name_is_a_file_name() {
        assert!(is_plain_file_name("app"));
        assert!(is_plain_file_name("my-app.exe"));
        for name in ["", ".", "..", "../app", "a/b", "/abs", r"a\b"] {
            assert!(!is_plain_file_name(name), "{name}");
        }
    }

    #[test]
    fn a_file_problem_names_the_cause_and_its_fix_without_os_codes() {
        use std::io::{Error, ErrorKind};
        let path = Path::new("out/x");
        let missing = file_problem("write", path, &Error::from(ErrorKind::NotFound));
        assert_eq!(
            missing,
            "very folder. much missing.\n\n  doge could not write out/x: not found\n\n\
             such fix: create the missing directory first, or pick another path"
        );
        let locked = file_problem("write", path, &Error::from(ErrorKind::PermissionDenied));
        assert!(locked.starts_with("very file. much locked."), "{locked}");
        #[cfg(unix)]
        for code in [2, 13, 20, 21] {
            let report = file_problem("write", path, &Error::from_raw_os_error(code));
            assert!(!report.contains("os error"), "{report}");
            assert!(!report.starts_with("very disk. much sad."), "{report}");
        }
    }
}
