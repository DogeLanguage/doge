//! Salt the build cache with the engine source, so any change to what a script
//! compiles to or links against invalidates cached script binaries. We hash the
//! non-test `.rs` files under `src/` of `doge-compiler` and `doge-runtime`, each
//! `Cargo.toml`, and `src/build.rs` (the generated crate's `Cargo.toml`
//! template), and expose the digest as `DOGE_ENGINE_HASH`, which
//! `cache.rs` folds into each script's cache key. In a packaged crate the sibling
//! crate directories are absent and the digest is constant; the crate version,
//! also in the key, covers that case because a published version never changes.
//!
//! It also copies the tested `Cargo.lock` into `OUT_DIR` as `script.Cargo.lock`,
//! which `src/build.rs` embeds and writes into every generated script crate.

#[path = "src/script_lock.rs"]
mod script_lock;

use std::path::{Path, PathBuf};

/// FNV-1a 64-bit offset basis and prime (the canonical constants) — kept in sync
/// with `cache.rs`, which uses the same hash for cache keys.
const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

const ENGINE_CRATES: [&str; 2] = ["doge-compiler", "doge-runtime"];

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    embed_script_lock(Path::new(&manifest));

    let mut files = Vec::new();
    for name in ENGINE_CRATES {
        let dir = Path::new(&manifest).join("..").join(name);
        if !dir.is_dir() {
            continue;
        }
        let src = dir.join("src");
        let cargo_toml = dir.join("Cargo.toml");
        println!("cargo:rerun-if-changed={}", src.display());
        println!("cargo:rerun-if-changed={}", cargo_toml.display());
        collect_engine_files(&src, &mut files);
        files.push(cargo_toml);
    }
    let script_manifest_template = Path::new(&manifest).join("src").join("build.rs");
    println!(
        "cargo:rerun-if-changed={}",
        script_manifest_template.display()
    );
    files.push(script_manifest_template);
    // Sort so the digest is independent of directory-read order.
    files.sort();

    let mut hash = FNV_OFFSET;
    for file in &files {
        if let Ok(bytes) = std::fs::read(file) {
            for byte in bytes {
                hash ^= byte as u64;
                hash = hash.wrapping_mul(FNV_PRIME);
            }
        }
    }

    println!("cargo:rustc-env=DOGE_ENGINE_HASH={hash:016x}");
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
/// `tests/` directories: tests never shape generated code.
fn collect_engine_files(dir: &Path, out: &mut Vec<PathBuf>) {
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
            collect_engine_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}
