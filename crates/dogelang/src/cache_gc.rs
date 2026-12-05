//! Keeping the build cache bounded: a daily sweep of script entries nobody ran for
//! a month, and `doge cache clean`, which empties it.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::cache::{
    self, CACHEDIR_TAG, DEPS_DIR, LAST_USED, SCRIPTS_DIR, SCRIPT_PREFIX, TARGET_DIR,
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// A build sweeps at most this often.
const SWEEP_EVERY: Duration = DAY;
/// A script entry (and its binary) unused this long is removed by the sweep.
const UNUSED_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Its modification time records the last sweep.
const SWEEP_STAMP: &str = "last-sweep";

/// Best effort: a sweep that fails only leaves files behind.
pub fn collect_if_due(root: &Path) {
    let stamp = root.join(SWEEP_STAMP);
    let now = SystemTime::now();
    if modified(&stamp)
        .is_some_and(|last| now.duration_since(last).unwrap_or_default() < SWEEP_EVERY)
    {
        return;
    }
    if cache::touch(&stamp).is_err() {
        return;
    }
    if let Some(cutoff) = now.checked_sub(UNUSED_FOR) {
        sweep(root, cutoff);
    }
}

/// Removes every script entry last used before `cutoff`, with its build products.
fn sweep(root: &Path, cutoff: SystemTime) {
    let Ok(entries) = std::fs::read_dir(root.join(SCRIPTS_DIR)) else {
        return;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let last_used = [
            dir.join(LAST_USED),
            dir.join("src").join("main.rs"),
            dir.clone(),
        ]
        .iter()
        .find_map(|path| modified(path));
        if last_used.is_some_and(|used| used < cutoff) {
            let hash = entry.file_name().to_string_lossy().into_owned();
            remove_script(root, &hash);
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

/// The entry dir, then the binary and cargo's per-package files in every profile
/// dir (`target/release`, `target/<triple>/release`).
fn remove_script(root: &Path, hash: &str) {
    let _ = std::fs::remove_dir_all(root.join(SCRIPTS_DIR).join(hash));
    let package = format!("{SCRIPT_PREFIX}{hash}");
    let target = root.join(TARGET_DIR);
    let mut profiles = vec![target.join("release")];
    if let Ok(triples) = std::fs::read_dir(&target) {
        profiles.extend(triples.flatten().map(|t| t.path().join("release")));
    }
    for profile in profiles {
        for dir in [
            profile.clone(),
            profile.join("deps"),
            profile.join(".fingerprint"),
        ] {
            remove_package_files(&dir, &package);
        }
    }
}

fn remove_package_files(dir: &Path, package: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(package) else {
            continue;
        };
        if rest.is_empty() || rest.starts_with('-') || rest.starts_with('.') {
            let path = entry.path();
            let _ = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
        }
    }
}

/// `doge cache dir`.
pub fn print_dir() -> Result<(), String> {
    println!("{}", cache::root()?.display());
    Ok(())
}

/// `doge cache clean`: removes what doge put in the cache, never anything else
/// in a `DOGE_CACHE_DIR` that does not carry doge's cache tag.
pub fn clean() -> Result<(), String> {
    let root = cache::root()?;
    if !root.exists() {
        println!("such clean: {} is already empty", root.display());
        return Ok(());
    }
    if cache::root_is_custom() && !root.join(CACHEDIR_TAG).exists() {
        return Err(format!(
            "very careful. much refuse.\n\n  \
             DOGE_CACHE_DIR is {}, which has no {CACHEDIR_TAG} from doge, so doge deletes nothing there.\n\n\
             such fix: point DOGE_CACHE_DIR at doge's cache, or delete that directory yourself",
            root.display()
        ));
    }
    let owned: Vec<PathBuf> = [SCRIPTS_DIR, TARGET_DIR, DEPS_DIR, SWEEP_STAMP]
        .iter()
        .map(|name| root.join(name))
        .filter(|path| path.exists())
        .collect();
    let freed: u64 = owned.iter().map(|path| size_of(path)).sum();
    for path in &owned {
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        removed.map_err(|err| {
            format!(
                "very disk. much sad.\n\n  doge could not remove {}: {}\n\n\
                 such fix: stop any running doge build, then try again",
                path.display(),
                doge_runtime::os_problem(&err)
            )
        })?;
    }
    println!(
        "such clean: freed {} from {}",
        human_size(freed),
        root.display()
    );
    Ok(())
}

/// Symlinks are counted, never followed.
fn size_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| size_of(&entry.path())).sum())
        .unwrap_or(0)
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("doge-cache-gc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    fn touch(path: &Path, when: SystemTime) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create dirs");
        let file = std::fs::File::create(path).expect("create file");
        file.set_modified(when).expect("set mtime");
    }

    #[test]
    fn the_sweep_removes_only_entries_unused_for_a_month() {
        let root = scratch("sweep");
        let now = SystemTime::now();
        let old = now - Duration::from_secs(40 * 24 * 60 * 60);
        let (stale, fresh) = ("aaaaaaaaaaaaaaaa", "bbbbbbbbbbbbbbbb");
        touch(&root.join(SCRIPTS_DIR).join(stale).join(LAST_USED), old);
        touch(&root.join(SCRIPTS_DIR).join(fresh).join(LAST_USED), now);
        let release = root.join(TARGET_DIR).join("release");
        for hash in [stale, fresh] {
            touch(&release.join(format!("{SCRIPT_PREFIX}{hash}")), now);
            touch(
                &release
                    .join("deps")
                    .join(format!("{SCRIPT_PREFIX}{hash}-1f2e")),
                now,
            );
            touch(
                &release
                    .join(".fingerprint")
                    .join(format!("{SCRIPT_PREFIX}{hash}-1f2e"))
                    .join("bin"),
                now,
            );
        }
        touch(&release.join("deps").join("libdoge_runtime-77.rlib"), old);

        sweep(&root, now - UNUSED_FOR);

        assert!(!root.join(SCRIPTS_DIR).join(stale).exists());
        assert!(!release.join(format!("{SCRIPT_PREFIX}{stale}")).exists());
        assert!(!release
            .join("deps")
            .join(format!("{SCRIPT_PREFIX}{stale}-1f2e"))
            .exists());
        assert!(!release
            .join(".fingerprint")
            .join(format!("{SCRIPT_PREFIX}{stale}-1f2e"))
            .exists());
        assert!(root.join(SCRIPTS_DIR).join(fresh).exists());
        assert!(release.join(format!("{SCRIPT_PREFIX}{fresh}")).exists());
        assert!(release
            .join("deps")
            .join("libdoge_runtime-77.rlib")
            .exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_sweep_runs_at_most_once_a_day() {
        let root = scratch("daily");
        let entry = root.join(SCRIPTS_DIR).join("cccccccccccccccc");
        touch(&root.join(SWEEP_STAMP), SystemTime::now());
        touch(
            &entry.join(LAST_USED),
            SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60),
        );
        collect_if_due(&root);
        assert!(entry.exists(), "the stamp is fresh, so nothing is swept");
        touch(
            &root.join(SWEEP_STAMP),
            SystemTime::now() - Duration::from_secs(2 * 24 * 60 * 60),
        );
        collect_if_due(&root);
        assert!(!entry.exists(), "a day later the stale entry goes");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sizes_read_like_a_human_wrote_them() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(1_395_864_371), "1.3 GB");
    }
}
