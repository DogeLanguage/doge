//! The compiler resolves path dependencies itself; this module supplies what the
//! compiler crate deliberately leaves out: shelling out to `git`, caching the
//! checkout, and pinning it in `doge.lock` for reproducibility.

use std::path::{Path, PathBuf};
use std::process::Command;

use doge_compiler::{DependencyMap, GitRev};

use crate::cache;

const LOCK_NAME: &str = "doge.lock";

const GIT_MISSING: &str = "\
very git. much missing.

  a git dependency needs git, but it wasn't found.

such fix: install git from https://git-scm.com";

const NO_PROJECT: &str = "\
very project. much missing.

  doge found no doge.toml here or in any parent directory.

such fix: run doge new <name>, or pass a script path";

pub struct Located {
    pub entry: PathBuf,
    /// Empty for a bare script with no project.
    pub deps: DependencyMap,
    pub package_name: Option<String>,
}

/// An explicit path is the entry, and any enclosing `doge.toml` supplies its
/// dependencies; without one, the nearest project's `[package].entry` is used.
pub fn locate(explicit: Option<&str>) -> Result<Located, String> {
    match explicit {
        Some(path) => {
            let entry = PathBuf::from(path);
            let start = entry
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            match doge_compiler::discover_root(&start) {
                Some(root) => resolve_at(&root, Some(entry)),
                None => Ok(Located {
                    entry,
                    deps: DependencyMap::new(),
                    package_name: None,
                }),
            }
        }
        None => {
            let cwd = std::env::current_dir()
                .map_err(|err| format!("very lost. much confuse.\n\n  doge could not read the current directory: {err}"))?;
            let root = doge_compiler::discover_root(&cwd).ok_or_else(|| NO_PROJECT.to_string())?;
            resolve_at(&root, None)
        }
    }
}

/// Without an explicit entry, the manifest's `[package].entry` is used.
fn resolve_at(root: &Path, explicit_entry: Option<PathBuf>) -> Result<Located, String> {
    let manifest = doge_compiler::read_manifest(root).map_err(|diag| diag.render())?;
    let entry = explicit_entry.unwrap_or_else(|| root.join(&manifest.entry));
    let mut lock = Lock::load(root);
    let deps = {
        let deps_dir = cache::deps_root()?;
        let mut git = |url: &str, rev: &GitRev| ensure_git(&deps_dir, &mut lock, url, rev);
        doge_compiler::resolve_project(root, &mut git).map_err(|diag| diag.render())?
    };
    lock.save(root)?;
    Ok(Located {
        entry,
        deps,
        package_name: Some(manifest.name),
    })
}

/// A locked, already-cached checkout is reused offline, without git.
fn ensure_git(
    deps_dir: &Path,
    lock: &mut Lock,
    url: &str,
    rev: &GitRev,
) -> Result<PathBuf, String> {
    let spec = rev.as_ref_name().unwrap_or("default");
    let base = deps_dir.join("git").join(url_hash(url));

    if let Some(sha) = lock.get(url, spec) {
        let pinned = base.join(&sha);
        if pinned.join(doge_compiler::MANIFEST_NAME).is_file() {
            return Ok(pinned);
        }
    }

    detect_git()?;
    std::fs::create_dir_all(&base).map_err(disk_err)?;
    let staging = base.join(format!("staging-{}", url_hash(spec)));
    let _ = std::fs::remove_dir_all(&staging);
    git_clone(url, &staging)?;
    if let Some(reference) = rev.as_ref_name() {
        git_checkout(&staging, reference)?;
    }
    let sha = git_head(&staging)?;

    let pinned = base.join(&sha);
    if pinned.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    } else {
        std::fs::rename(&staging, &pinned).map_err(disk_err)?;
    }
    lock.set(url, spec, &sha);
    Ok(pinned)
}

fn detect_git() -> Result<(), String> {
    match Command::new("git").arg("--version").output() {
        Ok(output) if output.status.success() => Ok(()),
        _ => Err(GIT_MISSING.to_string()),
    }
}

fn git_clone(url: &str, dest: &Path) -> Result<(), String> {
    let output = Command::new("git")
        .args(["clone", "--quiet", url])
        .arg(dest)
        .output()
        .map_err(|_| GIT_MISSING.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(git_error("clone", url, &output))
    }
}

fn git_checkout(dir: &Path, reference: &str) -> Result<(), String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["checkout", "--quiet", reference])
        .output()
        .map_err(|_| GIT_MISSING.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(git_error(
            &format!("checkout {reference} of"),
            "the dependency",
            &output,
        ))
    }
}

fn git_head(dir: &Path) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|_| GIT_MISSING.to_string())?;
    if !output.status.success() {
        return Err(git_error("read the commit of", "the dependency", &output));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Framed as a dependency problem, not a doge bug: the repository, revision, or
/// network is the user's to fix.
fn git_error(action: &str, subject: &str, output: &std::process::Output) -> String {
    let detail = String::from_utf8_lossy(&output.stderr);
    let detail = detail.trim();
    format!(
        "very git. much fail.\n\n  doge could not {action} {subject}: {detail}\n\nsuch fix: check the git url, revision, and your network"
    )
}

fn url_hash(value: &str) -> String {
    crate::fnv::fnv1a_hex(value.as_bytes())
}

fn disk_err(err: std::io::Error) -> String {
    format!("very disk. much sad.\n\n  doge could not write its dependency cache: {err}")
}

/// Pinned commits for git dependencies, keyed by `(url, requested-spec)`. A corrupt
/// or missing lock is treated as empty and regenerated.
struct Lock {
    entries: Vec<LockEntry>,
}

struct LockEntry {
    url: String,
    spec: String,
    resolved: String,
}

impl Lock {
    fn load(root: &Path) -> Lock {
        let source = std::fs::read_to_string(root.join(LOCK_NAME)).unwrap_or_default();
        Lock {
            entries: parse_lock(&source),
        }
    }

    fn get(&self, url: &str, spec: &str) -> Option<String> {
        self.entries
            .iter()
            .find(|e| e.url == url && e.spec == spec)
            .map(|e| e.resolved.clone())
    }

    fn set(&mut self, url: &str, spec: &str, resolved: &str) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.url == url && e.spec == spec)
        {
            entry.resolved = resolved.to_string();
        } else {
            self.entries.push(LockEntry {
                url: url.to_string(),
                spec: spec.to_string(),
                resolved: resolved.to_string(),
            });
        }
    }

    fn save(&self, root: &Path) -> Result<(), String> {
        if self.entries.is_empty() {
            return Ok(());
        }
        std::fs::write(root.join(LOCK_NAME), self.render()).map_err(disk_err)
    }

    fn render(&self) -> String {
        let mut sorted: Vec<&LockEntry> = self.entries.iter().collect();
        sorted.sort_by(|a, b| (&a.url, &a.spec).cmp(&(&b.url, &b.spec)));

        let mut out = String::from("# doge.lock: generated by doge, do not edit\n");
        for entry in sorted {
            out.push_str(&format!(
                "\n[[git]]\nurl = {}\nrev = {}\nresolved = {}\n",
                basic_string(&entry.url),
                basic_string(&entry.spec),
                basic_string(&entry.resolved)
            ));
        }
        out
    }
}

/// A TOML basic string, so a `"` or `\\` in a url or rev cannot end the value early.
fn basic_string(value: &str) -> String {
    let mut out = String::from('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{0c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' || c == '\u{7f}' => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The value of a TOML basic string that is the whole of `text` (a trailing comment
/// aside), or `None` when it is malformed.
fn parse_basic_string(text: &str) -> Option<String> {
    let mut chars = text.strip_prefix('"')?.chars();
    let mut value = String::new();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => value.push(match chars.next()? {
                '"' => '"',
                '\\' => '\\',
                'b' => '\u{08}',
                't' => '\t',
                'n' => '\n',
                'f' => '\u{0c}',
                'r' => '\r',
                'u' => unicode_escape(&mut chars, 4)?,
                'U' => unicode_escape(&mut chars, 8)?,
                _ => return None,
            }),
            c => value.push(c),
        }
    }
    let rest = chars.as_str().trim();
    (rest.is_empty() || rest.starts_with('#')).then_some(value)
}

fn unicode_escape(chars: &mut std::str::Chars, digits: usize) -> Option<char> {
    let hex: String = chars.by_ref().take(digits).collect();
    if hex.len() != digits || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    char::from_u32(u32::from_str_radix(&hex, 16).ok()?)
}

/// Anything unrecognized is ignored, so an old or hand-edited lock never errors.
fn parse_lock(source: &str) -> Vec<LockEntry> {
    let mut entries = Vec::new();
    let mut url = None;
    let mut spec = None;
    let mut resolved = None;
    let mut flush =
        |url: &mut Option<String>, spec: &mut Option<String>, resolved: &mut Option<String>| {
            if let (Some(u), Some(s), Some(r)) = (url.take(), spec.take(), resolved.take()) {
                entries.push(LockEntry {
                    url: u,
                    spec: s,
                    resolved: r,
                });
            }
        };

    for line in source.lines() {
        let line = line.trim();
        if line == "[[git]]" {
            flush(&mut url, &mut spec, &mut resolved);
        } else if let Some(value) = lock_value(line, "url") {
            url = Some(value);
        } else if let Some(value) = lock_value(line, "rev") {
            spec = Some(value);
        } else if let Some(value) = lock_value(line, "resolved") {
            resolved = Some(value);
        }
    }
    flush(&mut url, &mut spec, &mut resolved);
    entries
}

fn lock_value(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?.trim_start();
    parse_basic_string(rest.strip_prefix('=')?.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_round_trips() {
        let source =
            "# doge.lock\n\n[[git]]\nurl = \"https://example.com/a.git\"\nrev = \"v1\"\nresolved = \"abc123\"\n";
        let mut lock = Lock {
            entries: parse_lock(source),
        };
        assert_eq!(
            lock.get("https://example.com/a.git", "v1").as_deref(),
            Some("abc123")
        );
        assert_eq!(lock.get("https://example.com/a.git", "v2"), None);

        lock.set("https://example.com/b.git", "default", "def456");
        assert_eq!(
            lock.get("https://example.com/b.git", "default").as_deref(),
            Some("def456")
        );
    }

    #[test]
    fn quotes_backslashes_and_control_characters_round_trip() {
        let mut lock = Lock {
            entries: Vec::new(),
        };
        let url = "https://example.com/a\"b\\c.git";
        let spec = "tag \"v1\"\\\n\t\u{7f}é";
        lock.set(url, spec, "abc123");
        let rendered = lock.render();
        assert!(
            rendered.contains(r#"url = "https://example.com/a\"b\\c.git""#),
            "{rendered}"
        );
        let reloaded = Lock {
            entries: parse_lock(&rendered),
        };
        assert_eq!(reloaded.get(url, spec).as_deref(), Some("abc123"));
        assert_eq!(reloaded.entries.len(), 1);
    }

    #[test]
    fn a_malformed_string_is_ignored() {
        for line in [
            r#"url = "unterminated"#,
            r#"url = "a" trailing"#,
            r#"url = "bad \q escape""#,
            r#"url = "short \u12""#,
            r#"url = "signed \u+123""#,
        ] {
            assert_eq!(lock_value(line, "url"), None, "{line}");
        }
        assert_eq!(
            lock_value(r#"url = "a\u00e9" # note"#, "url").as_deref(),
            Some("aé")
        );
    }

    #[test]
    fn setting_an_existing_key_updates_it() {
        let mut lock = Lock {
            entries: Vec::new(),
        };
        lock.set("u", "s", "one");
        lock.set("u", "s", "two");
        assert_eq!(lock.entries.len(), 1);
        assert_eq!(lock.get("u", "s").as_deref(), Some("two"));
    }
}
