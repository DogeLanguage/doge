//! The rustflags a script's build hands cargo: a `--remap-path-prefix` for each
//! directory of this machine that rustc reads sources from, so a built binary
//! names none of them, then the user's own `RUSTFLAGS`.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::cache;

/// What each directory reads as inside a built binary.
const CARGO_HOME_AS: &str = "/cargo";
const TOOLCHAIN_AS: &str = "/rust";
const CACHE_AS: &str = "/doge-cache";
const RUNTIME_AS: &str = "/doge-runtime";

/// Separates flags in `CARGO_ENCODED_RUSTFLAGS`.
const SEPARATOR: char = '\u{1f}';

/// The value for `CARGO_ENCODED_RUSTFLAGS`, which cargo prefers to every other
/// rustflags setting; the user's `RUSTFLAGS` come last, so their own remaps win.
pub fn encoded(build_dir: &Path, cache_root: &Path, runtime: Option<&Path>) -> String {
    let mut roots = vec![(cache_root.to_path_buf(), CACHE_AS)];
    roots.extend(cargo_home().map(|home| (home, CARGO_HOME_AS)));
    roots.extend(sysroot(build_dir).map(|root| (root, TOOLCHAIN_AS)));
    roots.extend(runtime.map(|runtime| (runtime.to_path_buf(), RUNTIME_AS)));
    let mut flags = remaps(roots);
    flags.extend(user_flags());
    flags.join(&SEPARATOR.to_string())
}

/// Changes whenever the flags change other than by where this machine keeps
/// its directories, which never changes what a binary does.
pub fn cache_salt() -> String {
    let mut parts = [CARGO_HOME_AS, TOOLCHAIN_AS, CACHE_AS, RUNTIME_AS].join(" ");
    for flag in user_flags() {
        parts.push(SEPARATOR);
        parts.push_str(&flag);
    }
    parts
}

/// rustc applies the last prefix that matches, so a longer (nested) one goes
/// after the shorter one it sits in. A directory reached through a link is
/// remapped under both spellings.
fn remaps(roots: Vec<(PathBuf, &str)>) -> Vec<String> {
    let mut pairs: Vec<(PathBuf, &str)> = Vec::new();
    for (root, shown) in roots {
        let Ok(root) = std::path::absolute(&root) else {
            continue;
        };
        if let Ok(canonical) = std::fs::canonicalize(&root) {
            if canonical != root {
                pairs.push((canonical, shown));
            }
        }
        pairs.push((root, shown));
    }
    pairs.sort_by_key(|(root, _)| root.as_os_str().len());
    pairs
        .into_iter()
        .map(|(root, shown)| format!("--remap-path-prefix={}={shown}", root.to_string_lossy()))
        .collect()
}

fn cargo_home() -> Option<PathBuf> {
    let candidates: &[(&str, &[&str])] = &[
        ("CARGO_HOME", &[]),
        ("HOME", &[".cargo"]),
        ("USERPROFILE", &[".cargo"]),
    ];
    cache::first_dir(candidates, cache::env_value)
}

/// The toolchain's root, where the standard library's sources live when the
/// `rust-src` component is installed.
fn sysroot(build_dir: &Path) -> Option<PathBuf> {
    let output = Command::new(crate::rust_version::rustc())
        .args(["--print", "sysroot"])
        .current_dir(build_dir)
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let text = String::from_utf8(output.stdout).ok()?;
    Some(PathBuf::from(text.trim_end())).filter(|root| !root.as_os_str().is_empty())
}

/// `CARGO_ENCODED_RUSTFLAGS` when set, else `RUSTFLAGS` split at whitespace, as
/// cargo reads them.
fn user_flags() -> Vec<String> {
    if let Ok(encoded) = std::env::var("CARGO_ENCODED_RUSTFLAGS") {
        return encoded
            .split(SEPARATOR)
            .filter(|flag| !flag.is_empty())
            .map(str::to_string)
            .collect();
    }
    cache::env_value("RUSTFLAGS")
        .map(|flags| flags.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::ScratchDir;

    #[test]
    fn a_nested_directory_is_remapped_after_the_one_it_sits_in() {
        let scratch = ScratchDir::new("rustflags").expect("create a scratch dir");
        let outer = scratch.path().join("missing");
        let inner = outer.join("inner");
        let flags = remaps(vec![(inner.clone(), "/in"), (outer.clone(), "/out")]);
        assert_eq!(
            flags,
            [
                format!("--remap-path-prefix={}=/out", outer.display()),
                format!("--remap-path-prefix={}=/in", inner.display()),
            ]
        );
    }
}
