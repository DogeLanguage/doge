//! Refusing to build scripts with a Rust older than the workspace `rust-version`,
//! so an outdated toolchain reads as a setup problem instead of a doge bug.

use std::path::Path;
use std::process::Command;

/// The oldest Rust that builds `doge-runtime` with the pinned script lockfile:
/// cargo sets this from `rust-version` in the workspace `Cargo.toml`.
const REQUIRED: &str = env!("CARGO_PKG_RUST_VERSION");

/// A `major.minor.patch` Rust version.
type Version = (u64, u64, u64);

/// Fail with a rendered message when the `rustc` a script build would use in
/// `build_dir` is older than `REQUIRED`. A `rustc` that cannot be run or whose
/// version cannot be read never blocks the build.
pub fn check(build_dir: &Path) -> Result<(), String> {
    let rustc = std::env::var_os("RUSTC")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "rustc".into());
    let Ok(output) = Command::new(rustc)
        .arg("-V")
        .current_dir(build_dir)
        .output()
    else {
        return Ok(());
    };
    if !output.status.success() {
        return Ok(());
    }
    match too_old(&String::from_utf8_lossy(&output.stdout), REQUIRED) {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

/// The rendered error when the `rustc -V` line names a version below `required`,
/// or `None` when it is new enough or either version cannot be parsed.
fn too_old(rustc_version: &str, required: &str) -> Option<String> {
    let found = rustc_version
        .strip_prefix("rustc ")?
        .split_whitespace()
        .next()?;
    if parse(found)? >= parse(required)? {
        return None;
    }
    Some(format!(
        "very rust. much old.\n\n  \
         doge builds scripts with Rust {required} or newer, but found Rust {found}.\n\n\
         such fix: update Rust with `rustup update stable`"
    ))
}

/// `X.Y` or `X.Y.Z`, ignoring a `-nightly`/`-beta.N` style suffix.
fn parse(version: &str) -> Option<Version> {
    let numbers = version.split('-').next()?;
    let mut parts = numbers.split('.').map(|part| part.parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next()??;
    let patch = match parts.next() {
        Some(patch) => patch?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_release_prerelease_and_short_versions() {
        assert_eq!(parse("1.86.0"), Some((1, 86, 0)));
        assert_eq!(parse("1.86"), Some((1, 86, 0)));
        assert_eq!(parse("1.90.0-nightly"), Some((1, 90, 0)));
        assert_eq!(parse("1.89.0-beta.3"), Some((1, 89, 0)));
        assert_eq!(parse("custom"), None);
        assert_eq!(parse("1.x.0"), None);
        assert_eq!(parse("1.2.3.4"), None);
    }

    #[test]
    fn an_older_rustc_is_reported_with_both_versions() {
        let message = too_old("rustc 1.80.0 (051478957 2024-07-21)\n", "1.86")
            .expect("1.80.0 is older than 1.86");
        assert_eq!(
            message,
            "very rust. much old.\n\n  \
             doge builds scripts with Rust 1.86 or newer, but found Rust 1.80.0.\n\n\
             such fix: update Rust with `rustup update stable`"
        );
    }

    #[test]
    fn the_required_version_and_newer_pass() {
        assert_eq!(too_old("rustc 1.86.0 (05f9846f8 2025-03-31)", "1.86"), None);
        assert_eq!(too_old("rustc 1.96.0 (ac68faa20 2026-05-25)", "1.86"), None);
        assert_eq!(too_old("rustc 2.0.0", "1.86"), None);
    }

    #[test]
    fn a_prerelease_compares_by_its_numbers() {
        assert_eq!(
            too_old("rustc 1.87.0-nightly (abc 2025-03-01)", "1.86"),
            None
        );
        assert!(too_old("rustc 1.85.0-beta.2 (abc 2025-01-01)", "1.86").is_some());
    }

    #[test]
    fn an_unreadable_version_never_blocks() {
        assert_eq!(too_old("rustc custom-build", "1.86"), None);
        assert_eq!(too_old("something else", "1.86"), None);
        assert_eq!(too_old("rustc 1.80.0", ""), None);
    }

    #[test]
    fn the_required_version_comes_from_the_workspace() {
        assert!(parse(REQUIRED).is_some(), "rust-version {REQUIRED:?}");
    }
}
