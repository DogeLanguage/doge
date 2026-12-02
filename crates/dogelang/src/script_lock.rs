//! Finding the `Cargo.lock` CI tested, which `build.rs` embeds so every generated
//! script crate builds with exactly those dependency versions.

use std::path::{Path, PathBuf};

/// The lockfile to embed, given the dogelang crate's manifest dir: the crate's own
/// `Cargo.lock` when it was installed from a published package, else the workspace
/// lockfile two levels up in a checkout. Never falls back to an unpinned build.
pub fn locate(manifest_dir: &Path) -> Result<PathBuf, String> {
    let candidates = [
        manifest_dir.join("Cargo.lock"),
        manifest_dir.join("..").join("..").join("Cargo.lock"),
    ];
    for candidate in &candidates {
        let Ok(text) = std::fs::read_to_string(candidate) else {
            continue;
        };
        if text.contains("name = \"doge-runtime\"") {
            return Ok(candidate.clone());
        }
        return Err(format!(
            "{} does not lock doge-runtime, so it cannot pin the dependencies of generated \
             scripts; restore the tested Cargo.lock",
            candidate.display()
        ));
    }
    Err(format!(
        "no Cargo.lock at {} or {}: dogelang embeds the tested lockfile to pin the dependencies \
         of generated scripts; build from a checkout or a published package, which both have one",
        candidates[0].display(),
        candidates[1].display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNTIME_LOCK: &str = "[[package]]\nname = \"doge-runtime\"\nversion = \"0.0.0\"\n";

    fn scratch(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("doge-script-lock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let manifest_dir = root.join("crates").join("dogelang");
        std::fs::create_dir_all(&manifest_dir).expect("create a scratch crate dir");
        manifest_dir
    }

    #[test]
    fn a_packaged_crate_uses_its_own_lockfile() {
        let manifest_dir = scratch("packaged");
        std::fs::write(manifest_dir.join("Cargo.lock"), RUNTIME_LOCK).expect("write lock");
        std::fs::write(manifest_dir.join("../../Cargo.lock"), RUNTIME_LOCK).expect("write lock");
        assert_eq!(locate(&manifest_dir), Ok(manifest_dir.join("Cargo.lock")));
    }

    #[test]
    fn a_checkout_uses_the_workspace_lockfile() {
        let manifest_dir = scratch("checkout");
        std::fs::write(manifest_dir.join("../../Cargo.lock"), RUNTIME_LOCK).expect("write lock");
        assert_eq!(
            locate(&manifest_dir),
            Ok(manifest_dir.join("..").join("..").join("Cargo.lock"))
        );
    }

    #[test]
    fn a_missing_lockfile_fails_instead_of_floating() {
        let manifest_dir = scratch("missing");
        let error = locate(&manifest_dir).expect_err("no lockfile must be an error");
        assert!(error.contains("no Cargo.lock"), "{error}");
    }

    #[test]
    fn a_lockfile_without_the_runtime_is_rejected() {
        let manifest_dir = scratch("foreign");
        std::fs::write(manifest_dir.join("../../Cargo.lock"), "version = 4\n").expect("write");
        let error = locate(&manifest_dir).expect_err("a foreign lockfile must be an error");
        assert!(error.contains("does not lock doge-runtime"), "{error}");
    }
}
