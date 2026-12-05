//! The build cache from the outside: one entry per script however it is spelled,
//! `doge cache dir`, and `doge cache clean`.

use std::path::{Path, PathBuf};

use crate::common::{cache_dir, doge, doge_cached};

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    dir
}

/// Cache entries whose generated program contains `marker`.
fn entries_holding(marker: &str) -> Vec<PathBuf> {
    std::fs::read_dir(cache_dir().join("scripts"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|entry| {
            std::fs::read_to_string(entry.join("src").join("main.rs"))
                .is_ok_and(|generated| generated.contains(marker))
        })
        .collect()
}

#[test]
fn one_script_reached_by_different_paths_is_one_cache_entry() {
    let dir = scratch("one-entry");
    std::fs::create_dir_all(dir.join("sub")).expect("create a subdir");
    let marker = "much one entry";
    std::fs::write(dir.join("same.doge"), format!("bark \"{marker}\"\nwow\n")).expect("script");
    for stale in entries_holding(marker) {
        std::fs::remove_dir_all(stale).expect("drop an entry an older compiler built");
    }
    let parent_spelling = Path::new("..").join("one-entry").join("same.doge");
    for spelling in [
        PathBuf::from("same.doge"),
        PathBuf::from("./same.doge"),
        Path::new("sub").join("..").join("same.doge"),
        parent_spelling,
        dir.join("same.doge"),
    ] {
        let output = doge_cached()
            .arg("bark")
            .arg(&spelling)
            .current_dir(&dir)
            .output()
            .expect("the doge binary should run");
        assert!(output.status.success(), "{}", spelling.display());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!("{marker}\n")
        );
    }
    assert_eq!(entries_holding(marker).len(), 1);
}

#[test]
fn cache_dir_prints_the_cache_location() {
    let output = doge()
        .args(["cache", "dir"])
        .env("DOGE_CACHE_DIR", "/somewhere/doge-cache")
        .output()
        .expect("the doge binary should run");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "/somewhere/doge-cache\n"
    );
}

#[test]
fn cache_clean_removes_only_what_doge_put_there() {
    let root = scratch("clean-cache");
    for file in [
        "scripts/abc/src/main.rs",
        "target/release/doge_script_abc",
        "deps/git/x/lock",
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create dirs");
        std::fs::write(path, "1234").expect("write a cached file");
    }
    std::fs::write(root.join("keep.txt"), "mine").expect("write a foreign file");
    let clean = || {
        doge()
            .args(["cache", "clean"])
            .env("DOGE_CACHE_DIR", &root)
            .output()
            .expect("the doge binary should run")
    };

    let refused = clean();
    assert_eq!(refused.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&refused.stderr).starts_with("very careful. much refuse."),
        "an untagged DOGE_CACHE_DIR is left alone"
    );
    assert!(root.join("scripts").exists());

    std::fs::write(
        root.join("CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    )
    .expect("tag the cache");
    let cleaned = clean();
    assert!(cleaned.status.success());
    assert_eq!(
        String::from_utf8_lossy(&cleaned.stdout),
        format!("such clean: freed 12 B from {}\n", root.display())
    );
    for gone in ["scripts", "target", "deps"] {
        assert!(!root.join(gone).exists(), "{gone} is removed");
    }
    assert!(
        root.join("keep.txt").exists(),
        "a file doge did not make stays"
    );
}
