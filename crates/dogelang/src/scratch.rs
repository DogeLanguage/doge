//! A unit test's scratch directory in the system temp dir, unique to that test and removed when
//! it drops, so a test leaves nothing behind whether it passes or fails.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static MADE: AtomicUsize = AtomicUsize::new(0);

pub struct ScratchDir(PathBuf);

impl ScratchDir {
    /// `tag` names the test in the directory; the process id and a per-process count keep
    /// parallel tests and concurrent test runs apart.
    pub fn new(tag: &str) -> std::io::Result<ScratchDir> {
        let count = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("doge-{tag}-{}-{count}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        Ok(ScratchDir(dir))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_tag_still_gives_each_test_its_own_dir() {
        let first = ScratchDir::new("twin").expect("create a scratch dir");
        let second = ScratchDir::new("twin").expect("create a scratch dir");
        assert_ne!(first.path(), second.path());
        let gone = first.path().to_path_buf();
        drop(first);
        assert!(!gone.exists());
        assert!(second.path().is_dir());
    }

    #[test]
    fn a_failing_test_still_removes_its_dir() {
        let mut seen = PathBuf::new();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let dir = ScratchDir::new("failing").expect("create a scratch dir");
            std::fs::write(dir.path().join("left.txt"), "wow").expect("write a file");
            seen = dir.path().to_path_buf();
            panic!("the test fails");
        }));
        assert!(outcome.is_err());
        assert!(!seen.as_os_str().is_empty() && !seen.exists());
    }
}
