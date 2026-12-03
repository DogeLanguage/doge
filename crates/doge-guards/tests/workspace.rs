use std::collections::{BTreeMap, BTreeSet};

use doge_guards::repo::{crate_dirs, read, read_rel};
use doge_guards::toml_lite::{self, dependency_name, entries, inline_get, is_dependency_section};
use doge_guards::yaml_lite::{self, Job};

const HOME: &str = "crates/doge-guards/tests/workspace.rs";
const CI: &str = ".github/workflows/ci.yml";
const RELEASE: &str = ".github/workflows/release.yml";
const VERIFY: &str = "scripts/verify.sh";
const AGGREGATE_JOB: &str = "ci";
const MSRV_JOB: &str = "msrv";
const PUBLISH_JOB: &str = "publish-crates";
const PACKAGE_JOB: &str = "package";
const PACKAGE_DRY_RUN: &str = "scripts/package-dry-run.sh";
const TOOLCHAIN_ACTION: &str = "dtolnay/rust-toolchain@";
const TOOLCHAIN_ENV: &str = "RUSTUP_TOOLCHAIN";
const JSCPD_CONFIG: &str = ".jscpd/rust.json";
const JSCPD_COMMAND: &str = "npx --yes jscpd@4.3.0 --config .jscpd/rust.json";
/// The duplication limits in `.jscpd/rust.json`. Each only goes down: a lower threshold, or a
/// smaller clone it counts, is stricter. Raising one needs the owner's approval.
const JSCPD_LIMITS: &[(&str, f64)] = &[("threshold", 0.0), ("minLines", 10.0), ("minTokens", 60.0)];

fn workspace_manifest() -> String {
    read_rel("Cargo.toml").expect("read the workspace Cargo.toml")
}

fn workflow_jobs(rel: &str) -> Vec<Job> {
    let text = read_rel(rel).unwrap_or_else(|error| panic!("read {rel}: {error}"));
    yaml_lite::jobs(&yaml_lite::parse(&text))
}

fn job<'a>(jobs: &'a [Job], id: &str, workflow: &str) -> &'a Job {
    jobs.iter()
        .find(|job| job.id == id)
        .unwrap_or_else(|| panic!("{workflow} has no `{id}` job; {HOME} expects one"))
}

struct Crate {
    name: String,
    publish: bool,
    internal_deps: BTreeSet<String>,
}

fn crates() -> Vec<Crate> {
    let manifests: Vec<String> = crate_dirs()
        .expect("list crates/*")
        .iter()
        .map(|dir| read(&dir.join("Cargo.toml")).expect("read a crate Cargo.toml"))
        .collect();
    let names: BTreeSet<String> = manifests
        .iter()
        .map(|text| toml_lite::get(text, "package", "name").expect("every crate names its package"))
        .collect();
    manifests
        .iter()
        .map(|text| Crate {
            name: toml_lite::get(text, "package", "name").expect("every crate names its package"),
            publish: toml_lite::get(text, "package", "publish").as_deref() != Some("false"),
            internal_deps: entries(text)
                .iter()
                .filter(|entry| {
                    is_dependency_section(&entry.section)
                        && !entry.section.ends_with("dev-dependencies")
                })
                .map(|entry| dependency_name(entry).to_string())
                .filter(|dep| names.contains(dep))
                .collect(),
        })
        .collect()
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
         (workspace.package.version) — cargo publish keeps only the version, so bump both together"
    );
}

#[test]
fn ci_msrv_job_tests_the_declared_rust_version() {
    let rust_version = toml_lite::get(&workspace_manifest(), "workspace.package", "rust-version")
        .expect("[workspace.package] sets rust-version");
    let jobs = workflow_jobs(CI);
    let msrv = job(&jobs, MSRV_JOB, CI);
    let toolchains: Vec<&str> = msrv
        .steps
        .iter()
        .filter_map(|step| step.uses.as_deref()?.strip_prefix(TOOLCHAIN_ACTION))
        .collect();
    assert_eq!(
        toolchains,
        vec![rust_version.as_str()],
        "{CI} `{MSRV_JOB}` must install `{TOOLCHAIN_ACTION}{rust_version}` — the rust-version in \
         Cargo.toml; update the workflow when the MSRV changes"
    );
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
fn release_publishes_every_public_crate_in_dependency_order() {
    let jobs = workflow_jobs(RELEASE);
    let publish = job(&jobs, PUBLISH_JOB, RELEASE);
    let listed: Vec<String> = publish
        .steps
        .iter()
        .filter_map(|step| step.run.as_deref())
        .find_map(|run| {
            let after = run.split("for crate in ").nth(1)?;
            Some(
                after
                    .split(';')
                    .next()?
                    .split_whitespace()
                    .map(str::to_string)
                    .collect(),
            )
        })
        .unwrap_or_else(|| panic!("{RELEASE} `{PUBLISH_JOB}` has no `for crate in …; do` loop"));
    let crates = crates();
    let public: BTreeSet<&str> = crates
        .iter()
        .filter(|krate| krate.publish)
        .map(|krate| krate.name.as_str())
        .collect();
    let listed_set: BTreeSet<&str> = listed.iter().map(String::as_str).collect();
    assert_eq!(
        listed_set, public,
        "{RELEASE} `{PUBLISH_JOB}` must publish exactly the crates without `publish = false` — \
         add a new public crate to the loop, or mark an internal one `publish = false`"
    );
    let position: BTreeMap<&str, usize> = listed
        .iter()
        .enumerate()
        .map(|(index, name)| (name.as_str(), index))
        .collect();
    for krate in crates.iter().filter(|krate| krate.publish) {
        for dep in &krate.internal_deps {
            let Some(dep_position) = position.get(dep.as_str()) else {
                panic!(
                    "{} is published but depends on {dep}, which is `publish = false` — publish \
                     {dep} too, or drop the dependency",
                    krate.name
                );
            };
            assert!(
                *dep_position < position[krate.name.as_str()],
                "{RELEASE} `{PUBLISH_JOB}` publishes {} before its dependency {dep} — move {dep} \
                 earlier; crates.io must have it first",
                krate.name
            );
        }
    }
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
        "{PACKAGE_DRY_RUN} is missing — {CI} `{PACKAGE_JOB}` runs it"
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
         other job — a job missing there can fail without blocking a merge"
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
fn ci_runs_the_duplication_check() {
    let runs = workflow_jobs(CI)
        .iter()
        .flat_map(|job| job.steps.iter().filter_map(|step| step.run.clone()))
        .any(|run| run.lines().any(|line| line.trim() == JSCPD_COMMAND));
    assert!(
        runs,
        "{CI} must run `{JSCPD_COMMAND}` in a job listed in the `{AGGREGATE_JOB}` needs, so a new \
         clone of 10+ lines fails the build"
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
        .filter(|job| job.id != AGGREGATE_JOB)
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
