//! Each script gets its own tiny Cargo project under the cache, all sharing one
//! target dir so `doge-runtime` compiles once.
use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::cache::{self, disk_err, BuildInputs, CachePaths};
use crate::script_crate::{self, RuntimeSource, SCRIPT_LOCK};
use crate::{cache_gc, cargo_failure, file_lock, rust_version, rustflags};

const RUST_MISSING: &str = "\
very rust. much missing.

  doge compiles through Rust's toolchain, but cargo wasn't found.

such fix: install Rust from https://rustup.rs";

/// Printed (on a terminal) before a cache miss starts cargo.
const COMPILING: &str = "such compile. much wait.";
const WAITING: &str = "such wait. another doge is building this script.";

/// What to build: the generated program, the runtime features it needs, and an
/// optional `--target` triple.
pub struct Request<'a> {
    pub generated: &'a str,
    pub features: &'a [&'a str],
    pub target: Option<&'a str>,
}

/// A failed build: its report, and the exit code it ends with (101 for a doge
/// bug, as for a panic).
pub struct Failure {
    pub report: String,
    pub code: u8,
}

impl From<String> for Failure {
    fn from(report: String) -> Failure {
        Failure {
            report,
            code: crate::EXIT_FAILURE,
        }
    }
}

/// Every error is a fully rendered, doge-flavored message ready to print.
pub fn ensure_binary(request: &Request) -> Result<PathBuf, Failure> {
    let source = script_crate::runtime_source();
    let runtime = source.path();
    let manifest_shape = script_crate::cargo_manifest("", runtime, request.features);
    let paths = cache::resolve(&BuildInputs {
        generated: request.generated,
        manifest: &manifest_shape,
        target: request.target,
        rustflags: &rustflags::cache_salt(),
    })?;
    let manifest = script_crate::cargo_manifest(&paths.package, runtime, request.features);
    let binary = if cache::cache_hit(&paths, request.generated, &manifest) {
        paths.binary.clone()
    } else {
        let stale = matches!(source, RuntimeSource::PublishedForStaleCheckout);
        build(&paths, &manifest, request, runtime, stale)?
    };
    cache_gc::collect_if_due(&paths.root);
    Ok(binary)
}

fn build(
    paths: &CachePaths,
    manifest: &str,
    request: &Request,
    runtime: Option<&Path>,
    stale_checkout: bool,
) -> Result<PathBuf, Failure> {
    detect_toolchain()?;
    // Two concurrent `cargo build`s of one cache entry can relink the binary under
    // each other ("os error 2"), so the lock holder builds and late arrivals reuse
    // its binary.
    file_lock::exclusive(&paths.entry_dir.join("build.lock"), WAITING, || {
        if cache::cache_hit(paths, request.generated, manifest) {
            return Ok(paths.binary.clone());
        }
        rust_version::check(&paths.entry_dir)?;
        write_entry(paths, manifest, request.generated)?;
        cache::mark_used(&paths.entry_dir);
        compile(paths, request.target, runtime, stale_checkout)?;
        Ok(paths.binary.clone())
    })
    .map_err(disk_err)?
}

/// Returns the exit code `doge bark` should end with: the script's own, or 128 plus
/// the signal that killed it.
pub fn spawn(binary: &Path, args: &[OsString]) -> Result<u8, String> {
    let mut command = Command::new(binary);
    crate::style::pass_color(&mut command);
    match command.args(args).status() {
        Ok(status) => Ok(crate::signal::exit_code(status)),
        Err(err) => Err(format!(
            "very run. much fail.\n\n  doge built your script but could not run it: {}\n\n\
             such fix: run doge cache clean, then build it again",
            doge_runtime::os_problem(&err)
        )),
    }
}

/// Copies through a temporary file in the destination directory renamed into
/// place, so the destination is never half-written and a running binary there is
/// replaced rather than overwritten.
pub fn install_binary(binary: &Path, dest: &Path) -> Result<(), String> {
    std::fs::read(binary)
        .and_then(|bytes| {
            let permissions = std::fs::metadata(binary)?.permissions();
            crate::atomic_write::write(dest, &bytes, Some(permissions))
        })
        .map_err(|err| crate::paths::write_problem(dest, &err))
}

fn detect_toolchain() -> Result<(), String> {
    match Command::new("cargo").arg("--version").output() {
        Ok(output) if output.status.success() => Ok(()),
        _ => Err(RUST_MISSING.to_string()),
    }
}

fn write_entry(paths: &CachePaths, manifest: &str, generated: &str) -> Result<(), String> {
    let src_dir = paths.entry_dir.join("src");
    std::fs::create_dir_all(&src_dir).map_err(disk_err)?;

    std::fs::write(paths.entry_dir.join("Cargo.toml"), manifest).map_err(disk_err)?;
    // Not `--locked`: cargo prunes the compiler-only packages and may switch the
    // `doge-runtime` source between path and registry, keeping every other pin.
    std::fs::write(paths.entry_dir.join("Cargo.lock"), SCRIPT_LOCK).map_err(disk_err)?;
    std::fs::write(src_dir.join("main.rs"), generated).map_err(disk_err)?;
    Ok(())
}

fn compile(
    paths: &CachePaths,
    target: Option<&str>,
    runtime: Option<&Path>,
    stale_checkout: bool,
) -> Result<(), Failure> {
    if std::io::stderr().is_terminal() {
        crate::style::eprint_block(&format!("{COMPILING}\n"));
    }
    let mut cargo = Command::new("cargo");
    cargo.args(["build", "--release", "--quiet", "--color", "never"]);
    if let Some(triple) = target {
        cargo.arg("--target").arg(triple);
    }
    let output = cargo
        .current_dir(&paths.entry_dir)
        .env("CARGO_TARGET_DIR", &paths.target_dir)
        .env(
            "CARGO_ENCODED_RUSTFLAGS",
            rustflags::encoded(&paths.entry_dir, &paths.root, runtime),
        )
        .output()
        .map_err(|_| Failure::from(RUST_MISSING.to_string()))?;
    if output.status.success() {
        return Ok(());
    }

    // Cargo's output is logged, never spilled on screen: the report names the
    // cause and points at the log.
    let log = paths.entry_dir.join("build.log");
    let mut captured = output.stdout;
    captured.extend_from_slice(&output.stderr);
    let _ = std::fs::write(&log, &captured);
    Err(cargo_failure::report(
        &String::from_utf8_lossy(&captured),
        &log,
        target,
        stale_checkout,
    ))
}
