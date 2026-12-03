//! A built script's crate pins the exact dependency versions the workspace
//! `Cargo.lock` tests, so user builds never float to newer releases.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use crate::common::cache_dir;

const SCRIPT: &str = "bark \"much pinned\"\nwow\n";

fn locked_packages(lock: &str) -> BTreeSet<(String, String, String)> {
    lock.split("[[package]]")
        .skip(1)
        .map(|block| {
            let field = |key: &str| {
                block
                    .lines()
                    .find_map(|line| line.strip_prefix(&format!("{key} = \"")))
                    .map(|rest| rest.trim_end_matches('"').to_string())
                    .unwrap_or_default()
            };
            (field("name"), field("version"), field("source"))
        })
        .collect()
}

/// The shared test cache's entries for [`SCRIPT`].
fn script_entries() -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(cache_dir().join("scripts")) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.expect("readable cache entry").path())
        .filter(|entry| {
            std::fs::read_to_string(entry.join("src").join("main.rs"))
                .is_ok_and(|stored| stored.contains("much pinned"))
        })
        .collect()
}

#[test]
fn a_built_script_locks_the_workspace_dependency_versions() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("script-lock");
    std::fs::create_dir_all(&dir).expect("create a scratch dir");
    let script = dir.join("pinned.doge");
    std::fs::write(&script, SCRIPT).expect("write the script");
    for stale in script_entries() {
        std::fs::remove_dir_all(stale).expect("remove an entry an older lock built");
    }

    let output = Command::new(env!("CARGO_BIN_EXE_doge"))
        .arg("bark")
        .arg(&script)
        .env("DOGE_CACHE_DIR", cache_dir())
        .output()
        .expect("the doge binary should run");
    assert!(
        output.status.success(),
        "doge bark failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let entries = script_entries();
    assert_eq!(entries.len(), 1, "one cache entry holds the script");
    let entry = &entries[0];
    let script_lock =
        std::fs::read_to_string(entry.join("Cargo.lock")).expect("the script crate has a lock");
    let workspace_lock =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"))
            .expect("read the workspace Cargo.lock");

    let script_packages = locked_packages(&script_lock);
    let workspace_packages = locked_packages(&workspace_lock);
    let unpinned: Vec<_> = script_packages
        .iter()
        .filter(|(name, _, _)| !name.starts_with("doge_script_"))
        .filter(|package| !workspace_packages.contains(*package))
        .collect();
    assert!(
        unpinned.is_empty(),
        "the script crate locked versions the workspace Cargo.lock does not: {unpinned:?}"
    );
    for name in ["doge-runtime", "regex", "num-bigint"] {
        assert!(
            script_packages.iter().any(|(locked, _, _)| locked == name),
            "the script crate should lock {name}"
        );
    }
    assert!(
        !script_packages
            .iter()
            .any(|(locked, _, _)| locked == "ureq"),
        "a script without howl never builds the HTTP client"
    );
}

#[test]
fn only_a_script_importing_howl_builds_the_http_client() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("script-lock-howl");
    std::fs::create_dir_all(&dir).expect("create a scratch dir");
    std::fs::write(
        dir.join("helper.doge"),
        "so howl\nsuch port:\n    return 80\nwow\nwow\n",
    )
    .expect("write the module");
    let script = dir.join("howling.doge");
    std::fs::write(&script, "so helper\nbark \"much howl\"\nwow\n").expect("write the script");

    let output = Command::new(env!("CARGO_BIN_EXE_doge"))
        .arg("bark")
        .arg(&script)
        .env("DOGE_CACHE_DIR", cache_dir())
        .output()
        .expect("the doge binary should run");
    assert!(
        output.status.success(),
        "doge bark failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let entry = std::fs::read_dir(cache_dir().join("scripts"))
        .expect("the scripts cache exists after a build")
        .map(|entry| entry.expect("readable cache entry").path())
        .find(|entry| {
            std::fs::read_to_string(entry.join("src").join("main.rs"))
                .is_ok_and(|stored| stored.contains("much howl"))
        })
        .expect("a cache entry holds the script");
    let manifest =
        std::fs::read_to_string(entry.join("Cargo.toml")).expect("the script crate has a manifest");
    assert!(
        manifest.contains("default-features = false, features = [\"http\"]"),
        "an imported module's howl turns the feature on:\n{manifest}"
    );
    let lock =
        std::fs::read_to_string(entry.join("Cargo.lock")).expect("the script crate has a lock");
    assert!(
        locked_packages(&lock)
            .iter()
            .any(|(name, _, _)| name == "ureq"),
        "the HTTP client is locked once howl is used"
    );
}
