use std::collections::BTreeSet;

use doge_guards::contract::fail_unless;
use doge_guards::md::sections;
use doge_guards::repo::read_rel;
use doge_guards::toml_lite::{self, entries, inline_get};
use doge_guards::yaml_lite::{self, step_input, steps_using, Job, Yaml};

const HOME: &str = "crates/doge-guards/tests/workspace.rs";
const CI: &str = ".github/workflows/ci.yml";
const VERIFY: &str = "scripts/verify.sh";
const AGGREGATE_JOB: &str = "ci";
const PROOF_JOB: &str = "proof";
const MSRV_JOB: &str = "msrv";
const PACKAGE_JOB: &str = "package";
const PACKAGE_DRY_RUN: &str = "scripts/package-dry-run.sh";
const TOOLCHAIN_ACTION: &str = "dtolnay/rust-toolchain";
const TOOLCHAIN_ENV: &str = "RUSTUP_TOOLCHAIN";
const JSCPD_CONFIG: &str = ".jscpd/rust.json";
const JSCPD_PACKAGE: &str = "tools/jscpd/package.json";
const JSCPD_LOCK: &str = "tools/jscpd/package-lock.json";
const JSCPD_INSTALL: &str = "npm ci --ignore-scripts --no-audit --no-fund --prefix tools/jscpd";
const JSCPD_COMMAND: &str = "tools/jscpd/node_modules/.bin/jscpd --config .jscpd/rust.json";
const CHANGELOG: &str = "CHANGELOG.md";
const VSCODE_CHANGELOG: &str = "editors/vscode/CHANGELOG.md";
/// The change types of Keep a Changelog 1.1, the only `###` headings a release section may use.
const CHANGE_TYPES: &[&str] = &[
    "Added",
    "Changed",
    "Deprecated",
    "Removed",
    "Fixed",
    "Security",
];
/// The duplication limits in `.jscpd/rust.json`. Each only goes down: a lower threshold, or a
/// smaller clone it counts, is stricter. Raising one needs the owner's approval.
const JSCPD_LIMITS: &[(&str, f64)] = &[("threshold", 0.0), ("minLines", 10.0), ("minTokens", 60.0)];

fn workspace_manifest() -> String {
    read_rel("Cargo.toml").expect("read the workspace Cargo.toml")
}

fn workflow(rel: &str) -> Yaml {
    let text = read_rel(rel).unwrap_or_else(|error| panic!("read {rel}: {error}"));
    yaml_lite::parse(&text)
}

fn workflow_jobs(rel: &str) -> Vec<Job> {
    yaml_lite::jobs(&workflow(rel))
}

fn job<'a>(jobs: &'a [Job], id: &str, workflow: &str) -> &'a Job {
    jobs.iter()
        .find(|job| job.id == id)
        .unwrap_or_else(|| panic!("{workflow} has no `{id}` job; {HOME} expects one"))
}

#[test]
fn internal_dependency_versions_match_the_workspace() {
    let manifest = workspace_manifest();
    let version = toml_lite::get(&manifest, "workspace.package", "version")
        .expect("[workspace.package] sets version");
    let stale: Vec<String> = entries(&manifest)
        .into_iter()
        .filter(|entry| entry.section == "workspace.dependencies")
        .filter(|entry| inline_get(&entry.value, "path").is_some())
        .filter(|entry| inline_get(&entry.value, "version").as_deref() != Some(version.as_str()))
        .map(|entry| entry.key)
        .collect();
    assert!(
        stale.is_empty(),
        "Cargo.toml [workspace.dependencies] {stale:?} must carry version = \"{version}\" \
         (workspace.package.version): cargo publish keeps only the version, so bump both together"
    );
}

#[test]
fn ci_msrv_job_tests_the_declared_rust_version() {
    let rust_version = toml_lite::get(&workspace_manifest(), "workspace.package", "rust-version")
        .expect("[workspace.package] sets rust-version");
    let ci = workflow(CI);
    let toolchains: Vec<Option<&str>> = steps_using(&ci, TOOLCHAIN_ACTION)
        .into_iter()
        .filter(|(job, _)| *job == MSRV_JOB)
        .map(|(_, step)| step_input(step, "toolchain"))
        .collect();
    assert_eq!(
        toolchains,
        vec![Some(rust_version.as_str())],
        "{CI} `{MSRV_JOB}` must install Rust {rust_version}, the rust-version in Cargo.toml, with \
         one `{TOOLCHAIN_ACTION}` step whose `with: toolchain:` is \"{rust_version}\"; update the \
         workflow when the MSRV changes"
    );
    let jobs = workflow_jobs(CI);
    let msrv = job(&jobs, MSRV_JOB, CI);
    let name = msrv.name.clone().unwrap_or_default();
    assert!(
        name.contains(&format!("({rust_version})")),
        "{CI} `{MSRV_JOB}` is named {name:?}; rename it to `msrv ({rust_version})` so the check \
         list shows the version it tests"
    );
}

#[test]
fn ci_msrv_job_runs_the_workspace_tests_on_the_declared_rust_version() {
    let rust_version = toml_lite::get(&workspace_manifest(), "workspace.package", "rust-version")
        .expect("[workspace.package] sets rust-version");
    let jobs = workflow_jobs(CI);
    let msrv = job(&jobs, MSRV_JOB, CI);
    let job_toolchain = msrv
        .env
        .iter()
        .find(|(key, _)| key == TOOLCHAIN_ENV)
        .map(|(_, value)| value.as_str());
    assert!(
        job_toolchain.is_none_or(|toolchain| toolchain == rust_version),
        "{CI} `{MSRV_JOB}` sets {TOOLCHAIN_ENV} to {job_toolchain:?}; it must be \"{rust_version}\", \
         the rust-version in Cargo.toml"
    );
    let selector = format!("+{rust_version}");
    let commands: Vec<Vec<&str>> = msrv
        .steps
        .iter()
        .filter_map(|step| step.run.as_deref())
        .flat_map(str::lines)
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|words| !words.is_empty())
        .collect();
    let off_toolchain: Vec<String> = commands
        .iter()
        .filter(|words| {
            job_toolchain.is_none()
                && words.iter().enumerate().any(|(index, word)| {
                    matches!(*word, "cargo" | "rustc")
                        && words
                            .get(index + 1)
                            .map(|next| next.trim_matches(['"', '\'']))
                            != Some(selector.as_str())
                })
        })
        .map(|words| words.join(" "))
        .collect();
    assert!(
        off_toolchain.is_empty(),
        "{CI} `{MSRV_JOB}` runs {off_toolchain:?} on the toolchain rust-toolchain.toml pins, not \
         Rust {rust_version}: set the job's `env: {TOOLCHAIN_ENV}: \"{rust_version}\"` (it also \
         reaches the cargo builds `doge` runs for scripts) or prefix each command `cargo \
         {selector}`"
    );
    let runs_tests = commands.iter().any(|words| {
        let words: Vec<&str> = words
            .iter()
            .copied()
            .filter(|word| *word != selector)
            .collect();
        words.starts_with(&["cargo", "test", "--workspace"])
    });
    assert!(
        runs_tests,
        "{CI} `{MSRV_JOB}` must run `cargo test --workspace --locked`: a `cargo check` alone never \
         builds a script, so it misses dependencies of generated crates that need a newer Rust"
    );
}

#[test]
fn ci_package_job_rehearses_the_publish() {
    let jobs = workflow_jobs(CI);
    let package = job(&jobs, PACKAGE_JOB, CI);
    let runs: Vec<&str> = package
        .steps
        .iter()
        .filter_map(|step| step.run.as_deref())
        .collect();
    assert_eq!(
        runs,
        vec![PACKAGE_DRY_RUN],
        "{CI} `{PACKAGE_JOB}` must run `{PACKAGE_DRY_RUN}` and nothing else: a bare `cargo package` \
         resolves sibling crates from crates.io while the version is already published, so it \
         proves nothing about the next release"
    );
    assert!(
        doge_guards::repo::path(PACKAGE_DRY_RUN).is_file(),
        "{PACKAGE_DRY_RUN} is missing, but {CI} `{PACKAGE_JOB}` runs it"
    );
}

#[test]
fn ci_aggregate_job_needs_every_other_job() {
    let jobs = workflow_jobs(CI);
    let aggregate = job(&jobs, AGGREGATE_JOB, CI);
    let others: BTreeSet<&str> = jobs
        .iter()
        .map(|job| job.id.as_str())
        .filter(|id| *id != AGGREGATE_JOB)
        .collect();
    let needs: BTreeSet<&str> = aggregate.needs.iter().map(String::as_str).collect();
    assert_eq!(
        needs, others,
        "{CI} `{AGGREGATE_JOB}` is the single required check, so its `needs:` must list every \
         other job: a job missing there can fail without blocking a merge"
    );
}

/// The number after `"key":` in a flat JSON object.
fn json_number(json: &str, key: &str) -> Option<f64> {
    let after_key = json.split(&format!("\"{key}\"")).nth(1)?;
    let value = after_key.trim_start().strip_prefix(':')?;
    let end = value.find([',', '}', '\n']).unwrap_or(value.len());
    value[..end].trim().parse().ok()
}

#[test]
fn duplication_limits_only_go_down() {
    let config =
        read_rel(JSCPD_CONFIG).unwrap_or_else(|error| panic!("read {JSCPD_CONFIG}: {error}"));
    let mut problems = Vec::new();
    for &(key, pinned) in JSCPD_LIMITS {
        match json_number(&config, key) {
            None => problems.push(format!("{key} is missing; set it to {pinned}")),
            Some(value) if value > pinned => problems.push(format!(
                "{key} rose from {pinned} to {value}; extract a shared helper for the new clone \
                 instead, raising a limit needs the owner's approval"
            )),
            Some(value) if value < pinned => problems.push(format!(
                "{key} fell from {pinned} to {value}; lower JSCPD_LIMITS in {HOME} to match"
            )),
            Some(_) => {}
        }
    }
    assert!(
        problems.is_empty(),
        "{JSCPD_CONFIG} and JSCPD_LIMITS in {HOME} must agree, and both only go down:\n  {}",
        problems.join("\n  ")
    );
}

#[test]
fn ci_runs_the_pinned_duplication_check() {
    let runs = workflow_jobs(CI)
        .iter()
        .find(|job| {
            let lines: Vec<String> = job
                .steps
                .iter()
                .filter_map(|step| step.run.as_deref())
                .flat_map(str::lines)
                .map(|line| line.trim().to_string())
                .collect();
            let install = lines.iter().position(|line| line == JSCPD_INSTALL);
            let check = lines.iter().position(|line| line == JSCPD_COMMAND);
            matches!((install, check), (Some(install), Some(check)) if install < check)
        })
        .map(|job| job.id.clone());
    assert!(
        runs.is_some(),
        "{CI} must run `{JSCPD_INSTALL}` and then `{JSCPD_COMMAND}` in one job listed in the \
         `{AGGREGATE_JOB}` needs, so a new clone of 10+ lines fails the build with the jscpd \
         version and dependencies {JSCPD_LOCK} pins"
    );
    let package =
        read_rel(JSCPD_PACKAGE).unwrap_or_else(|error| panic!("read {JSCPD_PACKAGE}: {error}"));
    let version = package
        .split("\"jscpd\"")
        .nth(1)
        .and_then(|rest| rest.split('"').nth(1))
        .unwrap_or_default();
    assert!(
        !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.'),
        "{JSCPD_PACKAGE} must pin jscpd to an exact version, not {version:?}"
    );
    let lock = read_rel(JSCPD_LOCK).unwrap_or_else(|error| panic!("read {JSCPD_LOCK}: {error}"));
    assert!(
        lock.contains(&format!(
            "\"node_modules/jscpd\": {{\n      \"version\": \"{version}\""
        )),
        "{JSCPD_LOCK} does not lock jscpd {version}; run `npm install --package-lock-only \
         --ignore-scripts` in tools/jscpd and commit the lockfile"
    );
}

fn changelog_problems(file: &str) -> Vec<String> {
    let text = read_rel(file).unwrap_or_else(|error| panic!("read {file}: {error}"));
    let mut problems = Vec::new();
    let releases: Vec<_> = sections(&text)
        .into_iter()
        .filter(|s| s.level == 2)
        .collect();
    if releases.first().map(|section| section.title) != Some("[Unreleased]") {
        problems.push(format!(
            "{file}: the first `##` section must be `## [Unreleased]`"
        ));
    }
    for release in releases.iter().skip(1) {
        let dated = release
            .title
            .split_once("] - ")
            .is_some_and(|(version, date)| {
                version.starts_with('[')
                    && version[1..].split('.').count() == 3
                    && date.len() == 10
                    && date.chars().all(|c| c.is_ascii_digit() || c == '-')
            });
        if !dated {
            problems.push(format!(
                "{file}:{}: `## {}` must read `## [X.Y.Z] - YYYY-MM-DD`",
                release.line, release.title
            ));
        }
    }
    for change in sections(&text).into_iter().filter(|s| s.level == 3) {
        if !CHANGE_TYPES.contains(&change.title) {
            problems.push(format!(
                "{file}:{}: `### {}` is not one of {CHANGE_TYPES:?}; mark a breaking change with \
                 a leading **Breaking:** under Changed or Removed",
                change.line, change.title
            ));
        }
    }
    problems
}

#[test]
fn changelogs_keep_an_unreleased_section_and_standard_headings() {
    fail_unless(
        [CHANGELOG, VSCODE_CHANGELOG]
            .into_iter()
            .flat_map(changelog_problems)
            .collect(),
        &format!(
            "{CHANGELOG} and {VSCODE_CHANGELOG} follow Keep a Changelog 1.1: user-visible changes \
             go under `## [Unreleased]` as they merge, and a release renames it in both to \
             `## [X.Y.Z] - YYYY-MM-DD` (the release guard checks for that section)."
        ),
    );
}

#[test]
fn json_number_reads_a_flat_key() {
    let json = "{\n  \"minLines\": 10,\n  \"threshold\": 0.5\n}";
    assert_eq!(json_number(json, "minLines"), Some(10.0));
    assert_eq!(json_number(json, "threshold"), Some(0.5));
    assert_eq!(json_number(json, "minTokens"), None);
}

/// One command per line, quotes dropped, a `cargo +toolchain` selector removed, spaces collapsed.
fn normalize(command: &str) -> Vec<String> {
    command
        .lines()
        .map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            words
                .iter()
                .enumerate()
                .filter(|(index, word)| {
                    !(word
                        .trim_matches(|c| c == '"' || c == '\'')
                        .starts_with('+')
                        && *index > 0
                        && words[index - 1] == "cargo")
                })
                .map(|(_, word)| word.replace(['"', '\''], ""))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect()
}

/// The script without comment lines and heredoc bodies, so usage text never counts as a command.
fn executable_lines(script: &str) -> String {
    let mut kept = Vec::new();
    let mut heredoc_end: Option<String> = None;
    for line in script.lines() {
        if let Some(end) = &heredoc_end {
            if line.trim() == end {
                heredoc_end = None;
            }
            continue;
        }
        if line.trim_start().starts_with('#') {
            continue;
        }
        if let Some((_, marker)) = line.split_once("<<").filter(|_| !line.contains("<<<")) {
            let marker = marker.trim_start_matches('-').trim();
            heredoc_end = Some(marker.trim_matches(|c| c == '\'' || c == '"').to_string());
        }
        kept.push(line);
    }
    kept.join("\n")
}

#[test]
fn ci_commands_run_in_verify_script() {
    let script = read_rel(VERIFY).unwrap_or_else(|error| panic!("read {VERIFY}: {error}"));
    let script_lines = normalize(&executable_lines(&script));
    let missing: Vec<String> = workflow_jobs(CI)
        .iter()
        .filter(|job| job.id != AGGREGATE_JOB && job.id != PROOF_JOB)
        .flat_map(|job| job.steps.iter().filter_map(|step| step.run.as_deref()))
        .flat_map(normalize)
        .filter(|command| {
            !script_lines
                .iter()
                .any(|line| line.contains(command.as_str()))
        })
        .collect();
    assert!(
        missing.is_empty(),
        "{VERIFY} must run every command CI runs, so a local pass predicts a green CI. Add a stage \
         for: {missing:?}"
    );
}

#[test]
fn executable_lines_skip_comments_and_heredocs_but_not_here_strings() {
    let script = "# cargo a\ncat <<'EOF'\ncargo b\nEOF\ngrep x <<<\"$y\"\ncargo c\n";
    assert_eq!(
        executable_lines(script),
        "cat <<'EOF'\ngrep x <<<\"$y\"\ncargo c"
    );
}

#[test]
fn normalize_drops_quotes_and_toolchain_selectors() {
    assert_eq!(
        normalize("run msrv cargo \"+$msrv\" check  --locked\n\n  node --test"),
        vec!["run msrv cargo check --locked", "node --test"]
    );
}

#[test]
fn every_profile_unwinds_on_panic() {
    let manifest = workspace_manifest();
    let aborting: Vec<String> = entries(&manifest)
        .iter()
        .filter(|entry| entry.section.starts_with("profile") && entry.key == "panic")
        .filter(|entry| entry.value.trim_matches('"') != "unwind")
        .map(|entry| format!("[{}] panic = {}", entry.section, entry.value))
        .collect();
    assert!(
        aborting.is_empty(),
        "{aborting:?}: the language server catches a compiler panic at its request boundary and \
         answers with an internal error, which an aborting panic would turn into a dead server; \
         keep every profile unwinding"
    );
}

const TEST_RELEASE: &str = "scripts/test-release.sh";
const VSCODE_MANIFEST: &str = "editors/vscode/package.json";
const VSCODE_LOCK: &str = "editors/vscode/package-lock.json";
const LICENSE: &str = "LICENSE";
const AGENT_FILES: &[&str] = &["AGENTS.md", "CLAUDE.md"];
const FUZZ_LOCK: &str = "fuzz/Cargo.lock";
const PR_TEMPLATE: &str = ".github/pull_request_template.md";
const CONTRIBUTING: &str = "CONTRIBUTING.md";
const CARGO_DENY_TOOL: &str = "cargo-deny@";
const REPO_BLOB: &str = "https://github.com/DogeLanguage/doge/blob/main/";
/// Cargo's release-profile defaults, which a crates.io `cargo install` builds with.
const CARGO_RELEASE_DEFAULTS: &[(&str, &str)] = &[
    ("overflow-checks", "false"),
    ("debug-assertions", "false"),
    ("opt-level", "3"),
    ("lto", "false"),
    ("codegen-units", "16"),
    ("debug", "false"),
    ("strip", "\"none\""),
    ("incremental", "false"),
    ("panic", "\"unwind\""),
];

fn workspace_version() -> String {
    toml_lite::get(&workspace_manifest(), "workspace.package", "version")
        .expect("[workspace.package] sets version")
}

fn read_or_panic(rel: &str) -> String {
    read_rel(rel).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

#[test]
fn release_tests_build_like_cargo_install() {
    let script = read_or_panic(TEST_RELEASE);
    let mut problems = Vec::new();
    for entry in entries(&workspace_manifest())
        .iter()
        .filter(|entry| entry.section == "profile.release")
    {
        match CARGO_RELEASE_DEFAULTS
            .iter()
            .find(|(key, _)| *key == entry.key)
        {
            None => problems.push(format!(
                "[profile.release] {} has no Cargo default in CARGO_RELEASE_DEFAULTS ({HOME})",
                entry.key
            )),
            Some((key, default)) => {
                let reset = format!("profile.release.{key}={default}");
                if !script.contains(&reset) {
                    problems.push(format!("{TEST_RELEASE} must pass `--config {reset}`"));
                }
            }
        }
    }
    fail_unless(
        problems,
        "crates.io drops the workspace [profile.release], so `cargo install dogelang` builds with \
         Cargo's defaults; the optimized stage tests that build by resetting every setting the \
         workspace profile changes.",
    );
}

/// The `"version"` values of a package.json or the root package of a package-lock.json.
fn npm_versions(text: &str, count: usize) -> Vec<String> {
    text.split("\"version\": \"")
        .skip(1)
        .take(count)
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_string)
        .collect()
}

#[test]
fn vscode_extension_version_follows_the_workspace() {
    let version = workspace_version();
    let manifest = npm_versions(&read_or_panic(VSCODE_MANIFEST), 1);
    let lock = npm_versions(&read_or_panic(VSCODE_LOCK), 2);
    assert!(
        manifest == [version.clone()] && lock == [version.clone(), version.clone()],
        "{VSCODE_MANIFEST} ({manifest:?}) and the root package of {VSCODE_LOCK} ({lock:?}) must \
         carry the workspace version {version}: the extension ships with each doge release under \
         its version. Run `npm version {version} --no-git-tag-version` in editors/vscode."
    );
}

fn public_crate_dirs() -> Vec<(String, std::path::PathBuf)> {
    doge_guards::repo::crate_dirs()
        .expect("list crates/*")
        .into_iter()
        .filter_map(|dir| {
            let manifest = doge_guards::repo::read(&dir.join("Cargo.toml")).ok()?;
            let public =
                toml_lite::get(&manifest, "package", "publish").as_deref() != Some("false");
            public.then_some((manifest, dir))
        })
        .collect()
}

#[test]
fn public_crates_ship_the_license_and_no_agent_files() {
    let license = read_or_panic(LICENSE);
    let mut problems = Vec::new();
    for (manifest, dir) in public_crate_dirs() {
        let name = doge_guards::repo::rel(&dir);
        if doge_guards::repo::read(&dir.join(LICENSE)).ok().as_deref() != Some(license.as_str()) {
            problems.push(format!(
                "{name}/{LICENSE} must be a copy of the root {LICENSE} (Apache-2.0 §4(a): every \
                 copy carries the license); `cp {LICENSE} {name}/`"
            ));
        }
        let exclude = toml_lite::get(&manifest, "package", "exclude").unwrap_or_default();
        for agent in AGENT_FILES {
            if dir.join(agent).exists() && !exclude.contains(&format!("\"{agent}\"")) {
                problems.push(format!(
                    "{name}/Cargo.toml must list \"{agent}\" in `[package] exclude`: agent \
                     instructions do not belong on crates.io"
                ));
            }
        }
    }
    fail_unless(
        problems,
        "Every published crate carries the license text and nothing else extra.",
    );
}

#[test]
fn crates_io_readme_links_are_absolute() {
    let readme = toml_lite::get(&workspace_manifest(), "workspace.package", "readme")
        .expect("[workspace.package] sets readme");
    let text = read_or_panic(&readme);
    let mut problems: Vec<String> = doge_guards::md::links(&text)
        .into_iter()
        .filter(|(_, target)| !target.contains("://") && !target.starts_with('#'))
        .map(|(line, target)| format!("{readme}:{line}: link `{target}`"))
        .collect();
    for (index, line) in text.lines().enumerate() {
        for src in line.split("src=\"").skip(1) {
            if !src.starts_with("https://") {
                problems.push(format!("{readme}:{}: image `{src}`", index + 1));
            }
        }
    }
    fail_unless(
        problems,
        &format!(
            "Every published crate shows {readme} on crates.io, which resolves a relative link \
             against the crate's folder; link `{REPO_BLOB}<path>` and embed images from \
             `https://raw.githubusercontent.com/DogeLanguage/doge/main/<path>`."
        ),
    );
}

/// Every `(name, version)` a Cargo.lock pins.
fn locked_packages(text: &str) -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    let mut name = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("name = ") {
            name = Some(value.trim_matches('"').to_string());
        } else if let Some(value) = line.strip_prefix("version = ") {
            if let Some(name) = name.take() {
                found.insert((name, value.trim_matches('"').to_string()));
            }
        }
    }
    found
}

/// The semver-compatible series a version belongs to: `1.2.3` → `1`, `0.4.3` → `0.4`.
fn compatible_series(version: &str) -> String {
    let parts: Vec<&str> = version.split(['.', '-', '+']).take(3).collect();
    match parts.as_slice() {
        ["0", "0", patch] => format!("0.0.{patch}"),
        ["0", minor, ..] => format!("0.{minor}"),
        [major, ..] => (*major).to_string(),
        [] => String::new(),
    }
}

/// A fuzz-only dependency may pull a series of a crate the shipped build never uses; within a
/// series the shipped build does use, the fuzzers must test the exact version it ships.
#[test]
fn fuzz_lockfile_pins_the_shipped_versions() {
    let shipped = locked_packages(&read_or_panic("Cargo.lock"));
    let shipped_series: BTreeSet<(String, String)> = shipped
        .iter()
        .map(|(name, version)| (name.clone(), compatible_series(version)))
        .collect();
    let drifted: Vec<String> = locked_packages(&read_or_panic(FUZZ_LOCK))
        .into_iter()
        .filter(|(name, version)| {
            shipped_series.contains(&(name.clone(), compatible_series(version)))
        })
        .filter(|package| !shipped.contains(package))
        .map(|(name, version)| format!("{name} {version}"))
        .collect();
    assert!(
        drifted.is_empty(),
        "{FUZZ_LOCK} pins {drifted:?}, versions Cargo.lock does not ship, so the fuzzers test \
         other code than users run. Sync it: `cp Cargo.lock fuzz/Cargo.lock && cargo +<fuzz \
         nightly> update --workspace --manifest-path fuzz/Cargo.toml`."
    );
}

#[test]
fn compatible_series_follows_cargo_semver() {
    assert_eq!(compatible_series("1.2.3"), "1");
    assert_eq!(compatible_series("0.4.3"), "0.4");
    assert_eq!(compatible_series("0.0.7"), "0.0.7");
    assert_eq!(compatible_series("0.2.0-rc.1"), "0.2");
}

#[test]
fn pr_template_lists_every_verify_stage() {
    let script = read_or_panic(VERIFY);
    let stages = script
        .lines()
        .find_map(|line| line.strip_prefix("STAGES="))
        .map(|list| list.trim_matches('"').replace(' ', ", "))
        .unwrap_or_else(|| panic!("{VERIFY} sets no STAGES"));
    let template = read_or_panic(PR_TEMPLATE);
    assert!(
        template.contains(&format!("`{VERIFY}` passes ({stages})")),
        "{PR_TEMPLATE} must list the {VERIFY} stages as `{VERIFY}` passes ({stages})."
    );
}

#[test]
fn contributing_installs_the_cargo_deny_ci_runs() {
    let pinned: Vec<String> = steps_using(&workflow(CI), "taiki-e/install-action")
        .into_iter()
        .filter_map(|(_, step)| step_input(step, "tool"))
        .filter(|tool| tool.starts_with(CARGO_DENY_TOOL))
        .map(str::to_string)
        .collect();
    assert_eq!(
        pinned.len(),
        1,
        "{CI} must install exactly one {CARGO_DENY_TOOL}X.Y.Z"
    );
    let install = format!("cargo install --locked {}", pinned[0]);
    for doc in [CONTRIBUTING, VERIFY] {
        assert!(
            read_or_panic(doc).contains(&install),
            "{doc} must tell contributors to run `{install}`, the cargo-deny CI runs"
        );
    }
}
