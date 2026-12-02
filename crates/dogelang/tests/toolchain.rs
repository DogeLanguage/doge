//! A Rust older than the workspace `rust-version` is a setup problem: `doge`
//! says so and never starts the build.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

#[test]
fn an_outdated_rustc_is_refused_before_the_build() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("old-rustc");
    let _ = std::fs::remove_dir_all(&root);
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).expect("create the fake toolchain dir");
    let rustc = bin.join("rustc");
    std::fs::write(
        &rustc,
        "#!/bin/sh\necho 'rustc 1.80.0 (051478957 2024-07-21)'\n",
    )
    .expect("write the fake rustc");
    std::fs::set_permissions(&rustc, std::fs::Permissions::from_mode(0o755))
        .expect("make the fake rustc executable");
    let script = root.join("old.doge");
    std::fs::write(&script, "bark \"much old\"\nwow\n").expect("write the script");
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .expect("build PATH");
    let cache = root.join("cache");

    let output = Command::new(env!("CARGO_BIN_EXE_doge"))
        .arg("bark")
        .arg(&script)
        .env("DOGE_CACHE_DIR", &cache)
        .env("PATH", path)
        .env_remove("RUSTC")
        .output()
        .expect("the doge binary should run");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr,
        format!(
            "very rust. much old.\n\n  \
             doge builds scripts with Rust {} or newer, but found Rust 1.80.0.\n\n\
             such fix: update Rust with `rustup update stable`\n",
            env!("CARGO_PKG_RUST_VERSION")
        )
    );
    let started: Vec<PathBuf> = std::fs::read_dir(cache.join("scripts"))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| entry.join("Cargo.toml").exists())
        .collect();
    assert!(started.is_empty(), "no build may start: {started:?}");
    assert!(!cache.join("target").exists(), "cargo must not have run");
}
