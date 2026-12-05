use std::path::{Path, PathBuf};

use crate::fnv::fnv1a_hex;
use crate::script_crate::SCRIPT_LOCK;

const NO_CACHE_HOME: &str = "\
very homeless. much confuse.

  doge could not find a place to cache builds: none of DOGE_CACHE_DIR, HOME, or the platform's cache variable is set.

such fix: set DOGE_CACHE_DIR to a writable directory";

/// Marks the root as a cache (bford.info/cachedir), so backup tools skip it and
/// `doge cache clean` knows a `DOGE_CACHE_DIR` really is one.
pub const CACHEDIR_TAG: &str = "CACHEDIR.TAG";
const CACHEDIR_TAG_TEXT: &str = "Signature: 8a477f597d28d172789f06886806bc55\n\
# This file is a cache directory tag created by doge.\n";

/// Touched on every use of a script entry, so the daily clean-up can tell which
/// entries are still wanted.
pub const LAST_USED: &str = "last-used";

/// `manifest` has its package name left empty: the name is derived from the key,
/// so it cannot be part of it.
pub struct BuildInputs<'a> {
    pub generated: &'a str,
    pub manifest: &'a str,
    /// The `--target` triple; `None` builds for the host.
    pub target: Option<&'a str>,
    /// [`crate::rustflags::cache_salt`].
    pub rustflags: &'a str,
}

/// Salted with the crate version, the `doge-runtime` source hash, and the embedded
/// script lockfile hash, then taken over the build inputs, so anything that
/// changes the binary changes the key.
fn cache_key(inputs: &BuildInputs) -> String {
    cache_key_from(
        env!("CARGO_PKG_VERSION"),
        env!("DOGE_RUNTIME_HASH"),
        &fnv1a_hex(SCRIPT_LOCK.as_bytes()),
        inputs,
    )
}

/// Explicit inputs, so the salting is testable without the compiled-in constants.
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
        inputs.target.unwrap_or(""),
        inputs.rustflags,
    ] {
        buf.extend_from_slice(part.as_bytes());
        buf.push(0);
    }
    fnv1a_hex(&buf)
}

#[derive(Clone, Copy)]
pub(crate) enum Platform {
    MacOs,
    Windows,
    OtherUnix,
}

pub(crate) const PLATFORM: Platform = if cfg!(target_os = "macos") {
    Platform::MacOs
} else if cfg!(windows) {
    Platform::Windows
} else {
    Platform::OtherUnix
};

pub fn root() -> Result<PathBuf, String> {
    cache_root_from(PLATFORM, env_value)
}

/// An environment variable's value; set but empty counts as unset.
pub(crate) fn env_value(var: &str) -> Option<String> {
    std::env::var(var).ok().filter(|value| !value.is_empty())
}

/// Whether the root came from `DOGE_CACHE_DIR` rather than the platform default.
pub fn root_is_custom() -> bool {
    std::env::var_os("DOGE_CACHE_DIR").is_some_and(|value| !value.is_empty())
}

/// The platform's cache directory: `~/Library/Caches` on macOS, `%LOCALAPPDATA%` on
/// Windows, `$XDG_CACHE_HOME` (else `~/.cache`) elsewhere. `DOGE_CACHE_DIR` wins
/// everywhere. An explicit lookup, so every platform is testable on any host.
fn cache_root_from<F>(platform: Platform, lookup: F) -> Result<PathBuf, String>
where
    F: Fn(&str) -> Option<String>,
{
    if let Some(explicit) = lookup("DOGE_CACHE_DIR") {
        return anchored(PathBuf::from(explicit));
    }
    let candidates: &[(&str, &[&str])] = match platform {
        Platform::MacOs => &[("HOME", &["Library", "Caches", "doge"])],
        Platform::Windows => &[("LOCALAPPDATA", &["doge"]), ("HOME", &[".cache", "doge"])],
        Platform::OtherUnix => &[("XDG_CACHE_HOME", &["doge"]), ("HOME", &[".cache", "doge"])],
    };
    first_dir(candidates, lookup).ok_or_else(|| NO_CACHE_HOME.to_string())
}

/// A relative `DOGE_CACHE_DIR` is taken from the current directory, as cargo
/// resolves `CARGO_TARGET_DIR`: cargo runs inside the cache entry, where the
/// relative path would name another place.
fn anchored(dir: PathBuf) -> Result<PathBuf, String> {
    if dir.has_root() {
        return Ok(dir);
    }
    std::path::absolute(&dir).map_err(|err| {
        format!(
            "very lost. much confuse.\n\n  doge could not read the current directory: {}\n\n\
             such fix: set DOGE_CACHE_DIR to an absolute path",
            doge_runtime::os_problem(&err)
        )
    })
}

/// The first candidate whose variable is set: its value joined with the suffix.
/// An `XDG_` variable that is not an absolute path is ignored, as the XDG base
/// directory spec says.
pub(crate) fn first_dir<F>(candidates: &[(&str, &[&str])], lookup: F) -> Option<PathBuf>
where
    F: Fn(&str) -> Option<String>,
{
    candidates.iter().find_map(|(var, suffix)| {
        let base = PathBuf::from(lookup(var)?);
        if var.starts_with("XDG_") && !base.is_absolute() {
            return None;
        }
        Some(suffix.iter().fold(base, |path, part| path.join(part)))
    })
}

/// The cache root, created and tagged.
pub fn prepared_root() -> Result<PathBuf, String> {
    let root = root()?;
    let tag = root.join(CACHEDIR_TAG);
    if !tag.exists() {
        std::fs::create_dir_all(&root)
            .and_then(|()| std::fs::write(&tag, CACHEDIR_TAG_TEXT))
            .map_err(disk_err)?;
    }
    Ok(root)
}

pub struct CachePaths {
    pub root: PathBuf,
    /// Holds this script's Cargo.toml, Cargo.lock, and src/main.rs.
    pub entry_dir: PathBuf,
    /// Shared by every script.
    pub target_dir: PathBuf,
    pub binary: PathBuf,
    /// Carries the hash, so scripts never collide inside the shared target dir.
    pub package: String,
}

pub fn resolve(inputs: &BuildInputs) -> Result<CachePaths, String> {
    let root = prepared_root()?;
    let hash = cache_key(inputs);
    let package = format!("{SCRIPT_PREFIX}{hash}");
    let entry_dir = root.join(SCRIPTS_DIR).join(&hash);
    let target_dir = root.join(TARGET_DIR);
    let profile_dir = match inputs.target {
        Some(triple) => target_dir.join(triple).join("release"),
        None => target_dir.join("release"),
    };
    let binary = profile_dir.join(format!("{package}{}", exe_suffix(inputs.target)));
    Ok(CachePaths {
        root,
        entry_dir,
        target_dir,
        binary,
        package,
    })
}

pub const SCRIPTS_DIR: &str = "scripts";
pub const TARGET_DIR: &str = "target";
pub const DEPS_DIR: &str = "deps";
pub const SCRIPT_PREFIX: &str = "doge_script_";

/// The executable suffix of a target triple, the host's when there is none.
pub fn exe_suffix(target: Option<&str>) -> &'static str {
    match target {
        None => std::env::consts::EXE_SUFFIX,
        Some(triple) if triple.contains("windows") => ".exe",
        Some(_) => "",
    }
}

/// Shared across projects, so a given repository is cloned once per machine.
pub fn deps_root() -> Result<PathBuf, String> {
    Ok(prepared_root()?.join(DEPS_DIR))
}

/// The byte-identical stored sources guard against hash collisions and torn
/// writes. A hit marks the entry as used.
pub fn cache_hit(paths: &CachePaths, generated: &str, manifest: &str) -> bool {
    let stored = |file: &Path, expected: &str| {
        std::fs::read_to_string(file).is_ok_and(|content| content == expected)
    };
    let hit = paths.binary.exists()
        && stored(&paths.entry_dir.join("Cargo.toml"), manifest)
        && stored(&paths.entry_dir.join("src").join("main.rs"), generated);
    if hit {
        mark_used(&paths.entry_dir);
    }
    hit
}

/// Best effort: an entry that cannot be marked only risks an early clean-up.
pub fn mark_used(entry_dir: &Path) {
    let _ = touch(&entry_dir.join(LAST_USED));
}

/// Creates `path` if needed and sets its modification time to now.
pub fn touch(path: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?
        .set_modified(std::time::SystemTime::now())
}

pub fn disk_err(err: std::io::Error) -> String {
    format!(
        "very disk. much sad.\n\n  doge could not write its build cache: {}\n\n\
         such fix: free some disk space, or set DOGE_CACHE_DIR to a writable directory",
        doge_runtime::os_problem(&err)
    )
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
                target: None,
                rustflags: "",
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
    fn cache_key_changes_with_every_input() {
        let base = key("0.1.1", "rt", "lock", GENERATED, MANIFEST);
        for other in [
            key("0.1.1", "rt", "lock", "fn main() { }\n", MANIFEST),
            key(
                "0.1.1",
                "rt",
                "lock",
                GENERATED,
                "[package]\nname = \"\"\n\n",
            ),
            key("0.1.1", "bbbb", "lock", GENERATED, MANIFEST),
            key("0.1.1", "rt", "bbbb", GENERATED, MANIFEST),
            key("0.1.2", "rt", "lock", GENERATED, MANIFEST),
            cache_key_from(
                "0.1.1",
                "rt",
                "lock",
                &BuildInputs {
                    generated: GENERATED,
                    manifest: MANIFEST,
                    target: Some("x86_64-pc-windows-gnu"),
                    rustflags: "",
                },
            ),
            cache_key_from(
                "0.1.1",
                "rt",
                "lock",
                &BuildInputs {
                    generated: GENERATED,
                    manifest: MANIFEST,
                    target: None,
                    rustflags: "-Ctarget-cpu=native",
                },
            ),
        ] {
            assert_ne!(base, other);
        }
    }

    #[test]
    fn cache_key_is_sixteen_hex_digits() {
        let key = cache_key(&BuildInputs {
            generated: GENERATED,
            manifest: MANIFEST,
            target: None,
            rustflags: "",
        });
        assert_eq!(key.len(), 16);
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn a_target_triple_picks_its_executable_suffix() {
        assert_eq!(exe_suffix(Some("x86_64-pc-windows-msvc")), ".exe");
        assert_eq!(exe_suffix(Some("aarch64-unknown-linux-gnu")), "");
        assert_eq!(exe_suffix(None), std::env::consts::EXE_SUFFIX);
    }

    fn root_with(platform: Platform, vars: &[(&str, &str)]) -> Result<PathBuf, String> {
        cache_root_from(platform, |var| {
            vars.iter()
                .find(|(name, _)| *name == var)
                .map(|(_, value)| value.to_string())
                .filter(|value| !value.is_empty())
        })
    }

    const ALL: &[(&str, &str)] = &[
        ("DOGE_CACHE_DIR", "/explicit"),
        ("XDG_CACHE_HOME", "/xdg"),
        ("HOME", "/home/user"),
        ("LOCALAPPDATA", "/local"),
    ];

    #[test]
    fn doge_cache_dir_wins_on_every_platform() {
        for platform in [Platform::MacOs, Platform::Windows, Platform::OtherUnix] {
            assert_eq!(root_with(platform, ALL), Ok(PathBuf::from("/explicit")));
        }
    }

    #[test]
    fn a_relative_doge_cache_dir_is_taken_from_the_current_directory() {
        let cwd = std::env::current_dir().expect("cwd");
        let root = root_with(Platform::OtherUnix, &[("DOGE_CACHE_DIR", "relcache")]);
        assert_eq!(root, Ok(cwd.join("relcache")));
    }

    #[cfg(unix)]
    #[test]
    fn each_platform_uses_its_own_cache_directory() {
        let without_override = &ALL[1..];
        assert_eq!(
            root_with(Platform::MacOs, without_override),
            Ok(PathBuf::from("/home/user")
                .join("Library")
                .join("Caches")
                .join("doge"))
        );
        assert_eq!(
            root_with(Platform::Windows, without_override),
            Ok(PathBuf::from("/local").join("doge"))
        );
        assert_eq!(
            root_with(Platform::OtherUnix, without_override),
            Ok(PathBuf::from("/xdg").join("doge"))
        );
    }

    #[test]
    fn unix_falls_back_to_home_and_ignores_a_relative_xdg_cache_home() {
        assert_eq!(
            root_with(
                Platform::OtherUnix,
                &[("XDG_CACHE_HOME", "relative"), ("HOME", "/home/user")]
            ),
            Ok(PathBuf::from("/home/user").join(".cache").join("doge"))
        );
        assert_eq!(
            root_with(Platform::Windows, &[("HOME", "/home/user")]),
            Ok(PathBuf::from("/home/user").join(".cache").join("doge"))
        );
    }

    #[test]
    fn empty_values_are_skipped_and_nothing_set_is_an_error() {
        assert_eq!(
            root_with(
                Platform::OtherUnix,
                &[
                    ("DOGE_CACHE_DIR", ""),
                    ("XDG_CACHE_HOME", ""),
                    ("HOME", "/h")
                ]
            ),
            Ok(PathBuf::from("/h").join(".cache").join("doge"))
        );
        assert_eq!(
            root_with(Platform::OtherUnix, &[]),
            Err(NO_CACHE_HOME.to_string())
        );
    }
}
