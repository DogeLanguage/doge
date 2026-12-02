//! Salt the build cache with the `doge-runtime` source: a runtime change alters
//! what a script does without changing its generated code. We hash the non-test
//! `.rs` files under the runtime's `src/` plus its `Cargo.toml` and expose the
//! digest as `DOGE_RUNTIME_HASH`, which `cache.rs` folds into each script's cache
//! key. In a packaged crate the sibling runtime directory is absent and the digest
//! is constant; the generated crate then pins the runtime by exact version, and
//! that manifest is part of the key.
//!
//! It also copies the tested `Cargo.lock` into `OUT_DIR` as `script.Cargo.lock`,
//! which `src/build.rs` embeds and writes into every generated script crate.

#[path = "src/fnv.rs"]
mod fnv;
#[path = "src/script_lock.rs"]
mod script_lock;

use std::path::{Path, PathBuf};

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    embed_script_lock(Path::new(&manifest));

    let runtime = Path::new(&manifest).join("../doge-runtime");
    let mut files = Vec::new();
    if runtime.is_dir() {
        let src = runtime.join("src");
        let cargo_toml = runtime.join("Cargo.toml");
        println!("cargo:rerun-if-changed={}", src.display());
        println!("cargo:rerun-if-changed={}", cargo_toml.display());
        collect_source_files(&src, &mut files);
        files.push(cargo_toml);
    }
    // Sort so the digest is independent of directory-read order.
    files.sort();

    let mut bytes = Vec::new();
    for file in &files {
        if let Ok(content) = std::fs::read(file) {
            bytes.extend_from_slice(&content);
        }
    }
    println!(
        "cargo:rustc-env=DOGE_RUNTIME_HASH={}",
        fnv::fnv1a_hex(&bytes)
    );
}

/// Copy the tested lockfile to `OUT_DIR/script.Cargo.lock`, or fail the build:
/// without it scripts would resolve the newest dependency versions instead.
fn embed_script_lock(manifest_dir: &Path) {
    let lock = script_lock::locate(manifest_dir).unwrap_or_else(|error| panic!("{error}"));
    println!("cargo:rerun-if-changed={}", lock.display());
    let out_dir = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let embedded = Path::new(&out_dir).join("script.Cargo.lock");
    if let Err(error) = std::fs::copy(&lock, &embedded) {
        panic!("copy {} to {}: {error}", lock.display(), embedded.display());
    }
}

/// Every `.rs` file under `dir`, recursively, skipping `tests.rs` files and
/// `tests/` directories: tests never reach a script binary.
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
