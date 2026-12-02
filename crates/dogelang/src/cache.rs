use std::path::{Path, PathBuf};

use crate::build::SCRIPT_LOCK;
use crate::fnv::fnv1a_hex;

/// The message shown when no writable cache location can be found.
const NO_CACHE_HOME: &str = "\
very homeless. much confuse.

  doge could not find a place to cache builds — no DOGE_CACHE_DIR, XDG_CACHE_HOME, HOME, or LOCALAPPDATA is set.

such fix: set DOGE_CACHE_DIR to a writable directory";

/// What one script build consumes: the generated Rust and the generated crate's
/// `Cargo.toml` with its package name left empty (the name is derived from the
/// key, so it cannot be part of it).
pub struct BuildInputs<'a> {
    pub generated: &'a str,
    pub manifest: &'a str,
}

/// The 16-hex-digit cache key for a script build. Salted with the crate version, a
/// hash of the `doge-runtime` source (from `build.rs`), and a hash of the embedded
/// script lockfile, then taken over the build inputs themselves, so anything that
/// changes the binary changes the key.
fn cache_key(inputs: &BuildInputs) -> String {
    cache_key_from(
        env!("CARGO_PKG_VERSION"),
        env!("DOGE_RUNTIME_HASH"),
        &fnv1a_hex(SCRIPT_LOCK.as_bytes()),
        inputs,
    )
}

/// The cache key from its explicit inputs, so the salting can be tested without
/// depending on the compiled-in constants.
fn cache_key_from(
    version: &str,
    runtime_hash: &str,
    lock_hash: &str,
    inputs: &BuildInputs,
) -> String {
    let generated_hash = fnv1a_hex(inputs.generated.as_bytes());
    let manifest_hash = fnv1a_hex(inputs.manifest.as_bytes());
    let mut buf = Vec::new();
    for part in [
        version,
        runtime_hash,
        lock_hash,
        &generated_hash,
        &manifest_hash,
    ] {
        buf.extend_from_slice(part.as_bytes());
        buf.push(0);
    }
    fnv1a_hex(&buf)
}

/// Where the cache lives: `$DOGE_CACHE_DIR`, else `$XDG_CACHE_HOME/doge`, else
/// `$HOME/.cache/doge`, else `%LOCALAPPDATA%\doge` (the default Windows location).
/// Tests set `DOGE_CACHE_DIR` to stay out of the real cache.
fn cache_root() -> Result<PathBuf, String> {
    cache_root_from(|var| std::env::var(var).ok().filter(|value| !value.is_empty()))
}

/// The cache root from an explicit variable lookup, so the resolution chain can be
/// tested without mutating process-global env. `lookup` returns a variable's value,
/// or `None` when it is unset or empty. `LOCALAPPDATA` is last so it is a pure
/// fallback: a Unix shell on Windows that exports `HOME` still gets `$HOME/.cache/doge`.
fn cache_root_from<F>(lookup: F) -> Result<PathBuf, String>
where
    F: Fn(&str) -> Option<String>,
{
    for (var, suffix) in [
        ("DOGE_CACHE_DIR", None),
        ("XDG_CACHE_HOME", Some("doge")),
        ("HOME", Some(".cache/doge")),
        ("LOCALAPPDATA", Some("doge")),
    ] {
        if let Some(value) = lookup(var) {
            let mut root = PathBuf::from(value);
            if let Some(suffix) = suffix {
                root.push(suffix);
            }
            return Ok(root);
        }
    }
    Err(NO_CACHE_HOME.to_string())
}

/// The resolved cache locations for one script. The package name carries the
/// hash so different scripts never collide inside the shared target dir.
pub struct CachePaths {
    /// `<root>/scripts/<hash>/`: holds Cargo.toml, Cargo.lock, src/main.rs.
    pub entry_dir: PathBuf,
    /// `<root>/target` — shared, so `doge-runtime` compiles once for all scripts.
    pub target_dir: PathBuf,
    /// `<root>/target/release/doge_script_<hash>` (plus `.exe` on Windows).
    pub binary: PathBuf,
    /// `doge_script_<hash>` — the Cargo package and binary name.
    pub package: String,
}

/// Resolve every cache path for one script build, or a rendered error if no cache
/// home exists.
pub fn resolve(inputs: &BuildInputs) -> Result<CachePaths, String> {
    let root = cache_root()?;
    let hash = cache_key(inputs);
    let package = format!("doge_script_{hash}");
    let entry_dir = root.join("scripts").join(&hash);
    let target_dir = root.join("target");
    let binary = target_dir
        .join("release")
        .join(format!("{package}{}", std::env::consts::EXE_SUFFIX));
    Ok(CachePaths {
        entry_dir,
        target_dir,
        binary,
        package,
    })
}

/// Where fetched git dependencies are cached: `<root>/deps`. Shared across
/// projects, so a given repository is cloned once per machine.
pub fn deps_root() -> Result<PathBuf, String> {
    Ok(cache_root()?.join("deps"))
}

/// A cache hit needs both the built binary AND a stored `src/main.rs` and
/// `Cargo.toml` that read back byte-identical to this build's, which guards
/// against hash collisions and torn writes.
pub fn cache_hit(paths: &CachePaths, generated: &str, manifest: &str) -> bool {
    let stored = |file: &Path, expected: &str| {
        std::fs::read_to_string(file).is_ok_and(|content| content == expected)
    };
    paths.binary.exists()
        && stored(&paths.entry_dir.join("Cargo.toml"), manifest)
        && stored(&paths.entry_dir.join("src").join("main.rs"), generated)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENERATED: &str = "fn main() {}\n";
    const MANIFEST: &str = "[package]\nname = \"\"\n";

    fn key(version: &str, runtime: &str, lock: &str, generated: &str, manifest: &str) -> String {
        cache_key_from(
            version,
            runtime,
            lock,
            &BuildInputs {
                generated,
                manifest,
            },
        )
    }

    #[test]
    fn cache_key_is_stable_for_identical_inputs() {
        assert_eq!(
            key("0.1.1", "rt", "lock", GENERATED, MANIFEST),
            key("0.1.1", "rt", "lock", GENERATED, MANIFEST)
        );
    }

    #[test]
    fn cache_key_changes_with_the_generated_code() {
        assert_ne!(
            key("0.1.1", "rt", "lock", GENERATED, MANIFEST),
            key("0.1.1", "rt", "lock", "fn main() { }\n", MANIFEST)
        );
    }

    #[test]
    fn cache_key_changes_with_the_manifest() {
        assert_ne!(
            key("0.1.1", "rt", "lock", GENERATED, MANIFEST),
            key(
                "0.1.1",
                "rt",
                "lock",
                GENERATED,
                "[package]\nname = \"\"\n\n"
            )
        );
    }

    #[test]
    fn cache_key_changes_with_the_runtime_hash() {
        // A doge-runtime change alters behaviour without changing generated code.
        assert_ne!(
            key("0.1.1", "aaaa", "lock", GENERATED, MANIFEST),
            key("0.1.1", "bbbb", "lock", GENERATED, MANIFEST)
        );
    }

    #[test]
    fn cache_key_changes_with_the_script_lockfile() {
        // A dependency bump in the embedded Cargo.lock must rebuild cached binaries
        // so none keeps running against the old pins.
        assert_ne!(
            key("0.1.1", "rt", "aaaa", GENERATED, MANIFEST),
            key("0.1.1", "rt", "bbbb", GENERATED, MANIFEST)
        );
    }

    #[test]
    fn cache_key_changes_with_the_version() {
        assert_ne!(
            key("0.1.1", "rt", "lock", GENERATED, MANIFEST),
            key("0.1.2", "rt", "lock", GENERATED, MANIFEST)
        );
    }

    #[test]
    fn cache_key_is_sixteen_hex_digits() {
        let key = cache_key(&BuildInputs {
            generated: GENERATED,
            manifest: MANIFEST,
        });
        assert_eq!(key.len(), 16);
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
    }

    /// A lookup over a fixed `(var, value)` table, standing in for process env.
    fn fake_lookup<'a>(vars: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |var| {
            vars.iter()
                .find(|(name, _)| *name == var)
                .map(|(_, value)| value.to_string())
                .filter(|value| !value.is_empty())
        }
    }

    #[test]
    fn cache_root_prefers_doge_cache_dir_with_no_suffix() {
        let root = cache_root_from(fake_lookup(&[
            ("DOGE_CACHE_DIR", "/explicit"),
            ("XDG_CACHE_HOME", "/xdg"),
            ("HOME", "/home/user"),
            ("LOCALAPPDATA", "/local"),
        ]));
        assert_eq!(root, Ok(PathBuf::from("/explicit")));
    }

    #[test]
    fn cache_root_falls_back_to_localappdata_on_default_windows() {
        let root = cache_root_from(fake_lookup(&[(
            "LOCALAPPDATA",
            r"C:\Users\doge\AppData\Local",
        )]));
        assert_eq!(
            root,
            Ok(PathBuf::from(r"C:\Users\doge\AppData\Local").join("doge"))
        );
    }

    #[test]
    fn cache_root_home_beats_localappdata() {
        let root = cache_root_from(fake_lookup(&[
            ("HOME", "/home/user"),
            ("LOCALAPPDATA", r"C:\Local"),
        ]));
        assert_eq!(root, Ok(PathBuf::from("/home/user").join(".cache/doge")));
    }

    #[test]
    fn cache_root_skips_empty_values() {
        let root = cache_root_from(fake_lookup(&[
            ("DOGE_CACHE_DIR", ""),
            ("XDG_CACHE_HOME", ""),
            ("HOME", ""),
            ("LOCALAPPDATA", "/local"),
        ]));
        assert_eq!(root, Ok(PathBuf::from("/local").join("doge")));
    }

    #[test]
    fn cache_root_errors_when_nothing_is_set() {
        let root = cache_root_from(fake_lookup(&[]));
        assert_eq!(root, Err(NO_CACHE_HOME.to_string()));
    }
}
