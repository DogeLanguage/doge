use std::path::{Path, PathBuf};

/// Every `.doge` file directly in the repo-root `examples/` directory, sorted.
pub fn example_files() -> Vec<PathBuf> {
    // CARGO_MANIFEST_DIR is crates/doge-compiler; examples/ is two levels up.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples");
    let files = files_with_extension(&dir, "doge");
    assert!(
        !files.is_empty(),
        "no .doge examples found in {}",
        dir.display()
    );
    files
}

/// Every file directly in `dir` with extension `ext`, sorted.
pub fn files_with_extension(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("{} should be readable: {err}", dir.display()))
        .map(|entry| entry.expect("readable dir entry").path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some(ext))
        .collect();
    files.sort();
    files
}
