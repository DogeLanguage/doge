//! Replacing a file whole: the new contents go to a temporary file beside it,
//! which is then renamed over it, so a crash or a full disk never leaves the
//! file half-written.

use std::fs::{File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Writes `contents` to `path` through a temporary file in the same directory.
/// `permissions`, when given, are set on the new file before it takes the name.
pub fn write(path: &Path, contents: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
    let staging = staging_path(path);
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)
        .and_then(|mut file| fill(&mut file, contents, permissions))
        .and_then(|()| std::fs::rename(&staging, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&staging);
    }
    written
}

fn fill(file: &mut File, contents: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
    file.write_all(contents)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }
    file.sync_all()
}

/// `.<name>.<pid>.tmp` beside `path`: hidden, and unique to this process.
fn staging_path(path: &Path) -> PathBuf {
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    dir.join(format!(".{name}.{}.tmp", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_the_file_and_leaves_no_staging_file() {
        let dir = std::env::temp_dir().join(format!("doge-atomic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("a.txt");
        std::fs::write(&path, "old").expect("seed");
        write(&path, b"new", None).expect("replace");
        assert_eq!(std::fs::read_to_string(&path).expect("read back"), "new");
        let left: Vec<_> = std::fs::read_dir(&dir).expect("list").collect();
        assert_eq!(left.len(), 1, "only the file itself remains");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn keeps_the_permissions_it_is_given() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("doge-atomic-mode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("run.doge");
        std::fs::write(&path, "old").expect("seed");
        std::fs::set_permissions(&path, Permissions::from_mode(0o755)).expect("chmod");
        let mode = std::fs::metadata(&path).expect("stat").permissions();
        write(&path, b"new", Some(mode)).expect("replace");
        let after = std::fs::metadata(&path).expect("stat").permissions().mode();
        assert_eq!(after & 0o777, 0o755);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
