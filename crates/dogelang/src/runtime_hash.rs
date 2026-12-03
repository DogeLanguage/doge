use std::path::{Path, PathBuf};

use crate::fnv::fnv1a_hex;

/// The digest of the non-test `doge-runtime` source under `runtime` (its `src` tree and
/// `Cargo.toml`). Each file adds its `/`-separated relative path and its contents, each
/// length-prefixed, so moving text between files or renaming one changes the digest.
pub fn runtime_digest(runtime: &Path) -> String {
    let mut files = Vec::new();
    collect_source_files(&runtime.join("src"), &mut files);
    files.push(runtime.join("Cargo.toml"));
    files.sort();

    let mut framed = Vec::new();
    for file in &files {
        let Ok(content) = std::fs::read(file) else {
            continue;
        };
        let relative: Vec<String> = file
            .strip_prefix(runtime)
            .unwrap_or(file)
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect();
        for part in [relative.join("/").as_bytes(), content.as_slice()] {
            framed.extend_from_slice(&(part.len() as u64).to_le_bytes());
            framed.extend_from_slice(part);
        }
    }
    fnv1a_hex(&framed)
}

/// Skips `tests.rs` files and `tests/` directories: tests never reach a script
/// binary.
fn collect_source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .file_name()
            .is_some_and(|name| name == "tests" || name == "tests.rs")
        {
            continue;
        }
        if path.is_dir() {
            collect_source_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("doge-runtime-hash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (rel, content) in files {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().expect("a file has a parent"))
                .expect("create a scratch runtime dir");
            std::fs::write(path, content).expect("write a scratch runtime file");
        }
        root
    }

    fn digest(name: &str, files: &[(&str, &str)]) -> String {
        let root = runtime(name, files);
        let digest = runtime_digest(&root);
        let _ = std::fs::remove_dir_all(&root);
        digest
    }

    const BASE: &[(&str, &str)] = &[
        ("Cargo.toml", "[package]\n"),
        ("src/a.rs", "ab"),
        ("src/b.rs", "c"),
    ];

    #[test]
    fn identical_sources_hash_the_same() {
        assert_eq!(digest("same-1", BASE), digest("same-2", BASE));
    }

    #[test]
    fn moving_text_between_files_changes_the_digest() {
        let moved = &[
            ("Cargo.toml", "[package]\n"),
            ("src/a.rs", "a"),
            ("src/b.rs", "bc"),
        ];
        assert_ne!(digest("move-1", BASE), digest("move-2", moved));
    }

    #[test]
    fn renaming_a_file_changes_the_digest() {
        let renamed = &[
            ("Cargo.toml", "[package]\n"),
            ("src/a.rs", "ab"),
            ("src/c.rs", "c"),
        ];
        assert_ne!(digest("rename-1", BASE), digest("rename-2", renamed));
    }

    #[test]
    fn tests_never_change_the_digest() {
        let with_tests = &[
            ("Cargo.toml", "[package]\n"),
            ("src/a.rs", "ab"),
            ("src/b.rs", "c"),
            ("src/tests.rs", "#[test] fn t() {}"),
            ("src/ops/tests/x.rs", "#[test] fn x() {}"),
        ];
        assert_eq!(digest("tests-1", BASE), digest("tests-2", with_tests));
    }
}
