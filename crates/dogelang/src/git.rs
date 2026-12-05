//! The git commands behind git dependencies. Each repository has one mirror clone
//! under `<cache>/deps/git/<url-hash>/mirror`, fetched only when a revision must be
//! resolved or a locked commit is missing, and one checkout per commit beside it.
//! Positional arguments always follow `--` (or `--end-of-options`), so no url,
//! revision, or path can be read as an option.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use doge_compiler::{codes, FetchError, GitRev};

use crate::file_lock;

const MIRROR: &str = "mirror";
const WAITING: &str = "such wait. another doge is fetching this dependency.";

pub fn missing() -> FetchError {
    FetchError {
        code: codes::GIT_MISSING,
        message: "a git dependency needs git, but it wasn't found".to_string(),
        hint: "install git from https://git-scm.com".to_string(),
    }
}

fn failed(message: String, hint: &str) -> FetchError {
    FetchError {
        code: codes::GIT_FAILED,
        message,
        hint: hint.to_string(),
    }
}

fn disk(err: std::io::Error) -> FetchError {
    FetchError {
        code: codes::DEPENDENCY_CACHE_UNWRITABLE,
        message: format!(
            "doge could not write its dependency cache: {}",
            doge_runtime::os_problem(&err)
        ),
        hint: "free some disk space, or set DOGE_CACHE_DIR to a writable directory".to_string(),
    }
}

/// The repository's cache directory.
pub struct Repo<'a> {
    pub url: &'a str,
    pub base: PathBuf,
}

impl Repo<'_> {
    /// The commit `rev` names right now, after fetching the latest refs.
    pub fn resolve(&self, rev: &GitRev) -> Result<String, FetchError> {
        self.locked(|| {
            let mirror = self.fresh_mirror()?;
            let (spec, what) = match rev {
                GitRev::Default => ("HEAD".to_string(), "a default branch".to_string()),
                GitRev::Branch(name) => (format!("refs/heads/{name}"), format!("a branch {name}")),
                GitRev::Tag(name) => (format!("refs/tags/{name}"), format!("a tag {name}")),
                GitRev::Rev(sha) => (sha.clone(), format!("a commit {sha}")),
            };
            commit_of(&mirror, &spec).ok_or_else(|| {
                failed(
                    format!("{} has no {what}", self.url),
                    "check the rev, tag, or branch in doge.toml",
                )
            })
        })
    }

    /// The checkout of `sha`, made from the mirror (fetching it if the commit is not
    /// there yet). `None` when the repository does not have that commit.
    pub fn checkout(&self, sha: &str) -> Result<Option<PathBuf>, FetchError> {
        let dir = self.base.join(sha);
        if dir.is_dir() {
            return Ok(Some(dir));
        }
        self.locked(|| {
            if dir.is_dir() {
                return Ok(Some(dir.clone()));
            }
            let mirror = self.base.join(MIRROR);
            let mut have = mirror.is_dir() && commit_of(&mirror, sha).is_some();
            if !have {
                let mirror = self.fresh_mirror()?;
                have = commit_of(&mirror, sha).is_some();
            }
            if !have {
                return Ok(None);
            }
            let staging = self.staging("checkout");
            run(Command::new("git")
                .args(["clone", "--quiet", "--no-checkout", "--"])
                .arg(&mirror)
                .arg(&staging))
            .and_then(|_| {
                run(Command::new("git")
                    .arg("-C")
                    .arg(&staging)
                    .args(["checkout", "--quiet", "--detach", sha, "--"]))
            })
            .map_err(|detail| {
                let _ = std::fs::remove_dir_all(&staging);
                failed(
                    format!("doge could not check out {sha} of {}: {detail}", self.url),
                    "free some disk space, or run doge cache clean and try again",
                )
            })?;
            std::fs::rename(&staging, &dir).map_err(disk)?;
            Ok(Some(dir))
        })
    }

    /// The mirror with the remote's latest refs: cloned when absent, else fetched.
    fn fresh_mirror(&self) -> Result<PathBuf, FetchError> {
        let mirror = self.base.join(MIRROR);
        let hint = "check the git url and your network";
        if mirror.is_dir() {
            run(Command::new("git")
                .arg("-C")
                .arg(&mirror)
                .args(["fetch", "--quiet", "--prune", "origin"]))
            .map_err(|detail| {
                failed(format!("doge could not fetch {}: {detail}", self.url), hint)
            })?;
            return Ok(mirror);
        }
        let staging = self.staging("mirror");
        run(Command::new("git")
            .args(["clone", "--quiet", "--mirror", "--", self.url])
            .arg(&staging))
        .map_err(|detail| {
            let _ = std::fs::remove_dir_all(&staging);
            failed(format!("doge could not clone {}: {detail}", self.url), hint)
        })?;
        std::fs::rename(&staging, &mirror).map_err(disk)?;
        Ok(mirror)
    }

    fn staging(&self, what: &str) -> PathBuf {
        let staging = self
            .base
            .join(format!("staging-{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&staging);
        staging
    }

    /// One `doge` at a time touches a repository's cache directory.
    fn locked<T>(&self, work: impl FnOnce() -> Result<T, FetchError>) -> Result<T, FetchError> {
        file_lock::exclusive(&self.base.join("lock"), WAITING, work).map_err(disk)?
    }
}

/// The full commit id `spec` resolves to in `repo`, if any.
fn commit_of(repo: &Path, spec: &str) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "--verify", "--quiet", "--end-of-options"])
        .arg(format!("{spec}^{{commit}}"))
        .output()
        .ok()?;
    let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && crate::lockfile::is_commit_id(&sha)).then_some(sha)
}

/// Git's own complaint on failure: its first `fatal:`/`error:` line, else its last.
fn run(command: &mut Command) -> Result<Output, String> {
    let output = command
        .output()
        .map_err(|err| format!("git could not run: {}", doge_runtime::os_problem(&err)))?;
    if output.status.success() {
        return Ok(output);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let detail = lines
        .iter()
        .find_map(|line| {
            line.strip_prefix("fatal: ")
                .or_else(|| line.strip_prefix("error: "))
        })
        .or(lines.last().copied())
        .unwrap_or("git failed");
    Err(detail.to_string())
}

/// Whether `git` runs at all.
pub fn available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}
