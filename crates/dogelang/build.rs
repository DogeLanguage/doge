//! `DOGE_RUNTIME_HASH` salts the build cache with the `doge-runtime` source: a
//! runtime change alters what a script does without changing its generated code.
//! In a packaged crate the sibling runtime directory is absent and the digest is
//! constant; the generated crate then pins the runtime by exact version, and that
//! manifest is part of the key.

#[path = "src/fnv.rs"]
mod fnv;
#[path = "src/runtime_hash.rs"]
mod runtime_hash;
#[path = "src/script_lock.rs"]
mod script_lock;

use std::path::Path;

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    embed_script_lock(Path::new(&manifest));

    let runtime = Path::new(&manifest).join("../doge-runtime");
    if runtime.is_dir() {
        println!("cargo:rerun-if-changed={}", runtime.join("src").display());
        println!(
            "cargo:rerun-if-changed={}",
            runtime.join("Cargo.toml").display()
        );
    }
    println!(
        "cargo:rustc-env=DOGE_RUNTIME_HASH={}",
        runtime_hash::runtime_digest(&runtime)
    );
}

/// Fails the build without the lockfile: scripts would otherwise resolve the
/// newest dependency versions.
fn embed_script_lock(manifest_dir: &Path) {
    let lock = script_lock::locate(manifest_dir).unwrap_or_else(|error| panic!("{error}"));
    println!("cargo:rerun-if-changed={}", lock.display());
    let out_dir = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let embedded = Path::new(&out_dir).join("script.Cargo.lock");
    if let Err(error) = std::fs::copy(&lock, &embedded) {
        panic!("copy {} to {}: {error}", lock.display(), embedded.display());
    }
}
