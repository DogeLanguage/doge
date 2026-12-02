use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// The absolute path of a `/`-separated repo-relative path.
pub fn path(rel: &str) -> PathBuf {
    rel.split('/')
        .fold(repo_root(), |path, segment| path.join(segment))
}

/// File text with Windows line endings normalised, so a CRLF checkout measures the same.
pub fn read(path: &Path) -> io::Result<String> {
    fs::read_to_string(path).map(|text| text.replace("\r\n", "\n"))
}

pub fn read_rel(rel: &str) -> io::Result<String> {
    read(&path(rel))
}

/// The `/`-separated repo-relative form of a path under [`repo_root`].
pub fn rel(path: &Path) -> String {
    let relative = path.strip_prefix(repo_root()).unwrap_or(path);
    relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(segment) => Some(segment.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Every file with extension `ext` under `dir`, skipping build output and hidden directories,
/// sorted by repo-relative path.
pub fn files_with_extension(dir: &Path, ext: &str) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    collect(dir, ext, &mut found)?;
    found.sort_by_key(|path| rel(path));
    Ok(found)
}

fn collect(dir: &Path, ext: &str, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if path.is_dir() {
            if name != "target" && !name.starts_with('.') {
                collect(&path, ext, found)?;
            }
        } else if path.extension().is_some_and(|found_ext| found_ext == ext) {
            found.push(path);
        }
    }
    Ok(())
}

/// Every Rust source file under `crates/`.
pub fn rs_files() -> io::Result<Vec<PathBuf>> {
    files_with_extension(&path("crates"), "rs")
}

/// Every crate directory under `crates/` (one with a `Cargo.toml`), sorted.
pub fn crate_dirs() -> io::Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(path("crates"))? {
        let dir = entry?.path();
        if dir.join("Cargo.toml").is_file() {
            dirs.push(dir);
        }
    }
    dirs.sort();
    Ok(dirs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rel_is_slash_separated_and_repo_relative() {
        assert_eq!(
            rel(&path("crates/doge-guards/src/repo.rs")),
            "crates/doge-guards/src/repo.rs"
        );
    }

    #[test]
    fn rs_files_skip_target_and_include_this_file() {
        let files: Vec<String> = rs_files()
            .expect("list crates")
            .iter()
            .map(|p| rel(p))
            .collect();
        assert!(files.contains(&"crates/doge-guards/src/repo.rs".to_string()));
        assert!(files.iter().all(|file| !file.contains("/target/")));
        let mut sorted = files.clone();
        sorted.sort();
        assert_eq!(files, sorted);
    }
}
