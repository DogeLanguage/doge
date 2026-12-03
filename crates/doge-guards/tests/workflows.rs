use std::collections::{BTreeMap, BTreeSet};

use doge_guards::contract::fail_unless;
use doge_guards::repo::{crate_dirs, read, read_rel, workflow_files};
use doge_guards::toml_lite::{self, dependency_name, entries, is_dependency_section};
use doge_guards::yaml_lite::{self, step_input, steps_using, Yaml};

const HOME: &str = "crates/doge-guards/tests/workflows.rs";
const CI: &str = ".github/workflows/ci.yml";
const RELEASE: &str = ".github/workflows/release.yml";
const MSRV_JOB: &str = "msrv";
const PUBLISH_JOB: &str = "publish-crates";
const TOOLCHAIN_FILE: &str = "rust-toolchain.toml";
const FUZZ_TOOLCHAIN_FILE: &str = "fuzz/rust-toolchain.toml";
const FUZZ_SCRIPT: &str = "scripts/fuzz.sh";
const FUZZ_VERSION_VAR: &str = "CARGO_FUZZ_VERSION=";
const INSTALL_ACTION: &str = "taiki-e/install-action";
const CARGO_FUZZ_TOOL: &str = "cargo-fuzz@";
const TOOLCHAIN_ACTION: &str = "dtolnay/rust-toolchain";
const CHECKOUT_ACTION: &str = "actions/checkout";
const CACHE_ACTION: &str = "Swatinem/rust-cache";
const TRUSTED_PUBLISHING_ACTION: &str = "rust-lang/crates-io-auth-action";
const RELEASE_ENVIRONMENT: &str = "release";
const CRATES_IO_INDEX: &str = "https://index.crates.io/";

fn workflow(rel: &str) -> Yaml {
    let text = read_rel(rel).unwrap_or_else(|error| panic!("read {rel}: {error}"));
    yaml_lite::parse(&text)
}

fn workflow_job<'a>(workflow: &'a Yaml, id: &str, file: &str) -> &'a Yaml {
    workflow
        .get("jobs")
        .and_then(|jobs| jobs.get(id))
        .unwrap_or_else(|| panic!("{file} has no `{id}` job; {HOME} expects one"))
}

/// The `run:` scripts of a job's steps, joined.
fn job_script(job: &Yaml) -> String {
    job.get("steps")
        .map(Yaml::items)
        .unwrap_or_default()
        .iter()
        .filter_map(|step| step.str_at("run"))
        .collect::<Vec<_>>()
        .join("\n")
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

fn toolchain_channel(rel: &str) -> String {
    let text = read_rel(rel).unwrap_or_else(|error| panic!("read {rel}: {error}"));
    toml_lite::get(&text, "toolchain", "channel").unwrap_or_default()
}

fn is_exact_release(channel: &str) -> bool {
    channel.split('.').count() == 3 && channel.split('.').all(|part| part.parse::<u32>().is_ok())
}

/// `nightly-YYYY-MM-DD`: one dated nightly, never the moving `nightly` channel.
fn is_dated_nightly(channel: &str) -> bool {
    channel.strip_prefix("nightly-").is_some_and(|date| {
        let parts: Vec<&str> = date.split('-').collect();
        parts.len() == 3
            && parts
                .iter()
                .zip([4, 2, 2])
                .all(|(part, len)| part.len() == len && part.chars().all(|c| c.is_ascii_digit()))
    })
}

#[test]
fn workflows_build_with_the_pinned_toolchain() {
    let channel = toolchain_channel(TOOLCHAIN_FILE);
    let nightly = toolchain_channel(FUZZ_TOOLCHAIN_FILE);
    let mut problems = Vec::new();
    if !is_exact_release(&channel) {
        problems.push(format!(
            "{TOOLCHAIN_FILE} channel is {channel:?}; pin an exact release such as \"1.96.0\" so \
             a new stable never changes what clippy and rustdoc accept"
        ));
    }
    if !is_dated_nightly(&nightly) {
        problems.push(format!(
            "{FUZZ_TOOLCHAIN_FILE} channel is {nightly:?}; pin a dated nightly such as \
             \"nightly-2026-12-03\" so a nightly regression never fails CI"
        ));
    }
    for file in workflow_files().expect("list workflows") {
        let workflow = workflow(&file);
        for (job, step) in steps_using(&workflow, TOOLCHAIN_ACTION) {
            if file == CI && job == MSRV_JOB {
                continue;
            }
            let fuzzes = job_script(workflow_job(&workflow, job, &file)).contains(FUZZ_SCRIPT);
            let (source, expected) = if fuzzes {
                (FUZZ_TOOLCHAIN_FILE, &nightly)
            } else {
                (TOOLCHAIN_FILE, &channel)
            };
            let installed = step_input(step, "toolchain");
            if installed != Some(expected.as_str()) {
                problems.push(format!(
                    "{file} `{job}` installs {installed:?}, not the {source} channel \"{expected}\""
                ));
            }
        }
    }
    fail_unless(
        problems,
        &format!(
            "{TOOLCHAIN_FILE} is the one Rust release CI, the release build, and local builds use; \
             bump it and every `{TOOLCHAIN_ACTION}` `with: toolchain:` together (the msrv job \
             keeps the rust-version, and jobs running {FUZZ_SCRIPT} install the \
             {FUZZ_TOOLCHAIN_FILE} nightly)."
        ),
    );
}

#[test]
fn ci_installs_the_cargo_fuzz_the_script_names() {
    let script =
        read_rel(FUZZ_SCRIPT).unwrap_or_else(|error| panic!("read {FUZZ_SCRIPT}: {error}"));
    let version = script
        .lines()
        .find_map(|line| line.trim().strip_prefix(FUZZ_VERSION_VAR))
        .map(unquoted)
        .unwrap_or_else(|| panic!("{FUZZ_SCRIPT} sets no {FUZZ_VERSION_VAR}\"X.Y.Z\""));
    let mut problems = Vec::new();
    for file in workflow_files().expect("list workflows") {
        let workflow = workflow(&file);
        for (job, step) in steps_using(&workflow, INSTALL_ACTION) {
            let tool = step_input(step, "tool").unwrap_or_default();
            if let Some(pinned) = tool.strip_prefix(CARGO_FUZZ_TOOL) {
                if pinned != version {
                    problems.push(format!(
                        "{file} `{job}` installs {CARGO_FUZZ_TOOL}{pinned}, but {FUZZ_SCRIPT} \
                         names {version}"
                    ));
                }
            }
        }
    }
    fail_unless(
        problems,
        &format!(
            "CI fuzzes with the cargo-fuzz release {FUZZ_SCRIPT} tells contributors to install; \
             bump {FUZZ_VERSION_VAR} and every `{INSTALL_ACTION}` `tool: {CARGO_FUZZ_TOOL}` \
             together."
        ),
    );
}

#[test]
fn dated_nightly_needs_a_full_date() {
    assert!(is_dated_nightly("nightly-2026-12-03"));
    for channel in [
        "nightly",
        "nightly-2026-12",
        "nightly-26-12-03",
        "1.96.0",
        "stable",
    ] {
        assert!(!is_dated_nightly(channel), "{channel}");
    }
}

/// What a release's `cargo publish` commands upload.
#[derive(Debug, PartialEq, Eq)]
enum PublishPlan {
    /// `cargo publish --workspace`: every crate without `publish = false` that is not
    /// `--exclude`d, ordered by cargo.
    Workspace { excluded: Vec<String> },
    /// `cargo publish -p <crate>` per crate, in this order (a `for` loop variable expanded).
    Crates(Vec<String>),
}

fn unquoted(word: &str) -> &str {
    word.trim_matches(['"', '\''])
}

/// Reads the publish plan from shell text: `cargo publish --workspace`, or `cargo publish -p X`
/// with `X` a crate name or the variable of an enclosing `for X in a b c; do` loop.
fn publish_plan(script: &str) -> Option<PublishPlan> {
    let mut loops: Vec<(String, Vec<String>)> = Vec::new();
    let mut crates = Vec::new();
    let mut publishes = false;
    for line in script.lines() {
        if let Some((var, list)) = line
            .trim()
            .strip_prefix("for ")
            .and_then(|rest| rest.split_once(" in "))
        {
            let list = list.split(';').next().unwrap_or_default();
            loops.push((
                var.trim().to_string(),
                list.split_whitespace()
                    .map(|word| unquoted(word).to_string())
                    .collect(),
            ));
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(at) = words
            .windows(2)
            .position(|pair| pair == ["cargo", "publish"])
        else {
            continue;
        };
        publishes = true;
        let args = &words[at + 2..];
        if args.contains(&"--workspace") {
            let excluded = args
                .windows(2)
                .filter(|pair| pair[0] == "--exclude")
                .map(|pair| unquoted(pair[1]).to_string())
                .collect();
            return Some(PublishPlan::Workspace { excluded });
        }
        let package = args
            .windows(2)
            .find(|pair| pair[0] == "-p" || pair[0] == "--package")
            .map(|pair| pair[1])
            .or_else(|| args.iter().find_map(|arg| arg.strip_prefix("--package=")));
        let Some(package) = package.map(unquoted) else {
            continue;
        };
        match package.strip_prefix('$') {
            Some(var) => {
                let var = var.trim_start_matches('{').trim_end_matches('}');
                if let Some((_, list)) = loops.iter().rev().find(|(name, _)| name == var) {
                    crates.extend(list.iter().cloned());
                }
            }
            None => crates.push(package.to_string()),
        }
    }
    publishes.then_some(PublishPlan::Crates(crates))
}

#[test]
fn release_publishes_every_public_crate_in_dependency_order() {
    let release = workflow(RELEASE);
    let script = job_script(workflow_job(&release, PUBLISH_JOB, RELEASE));
    let plan = publish_plan(&script)
        .unwrap_or_else(|| panic!("{RELEASE} `{PUBLISH_JOB}` runs no `cargo publish`"));
    let crates = crates();
    let listed = match plan {
        PublishPlan::Crates(listed) => listed,
        PublishPlan::Workspace { excluded } => {
            let skipped: Vec<&String> = excluded
                .iter()
                .filter(|name| {
                    crates
                        .iter()
                        .any(|krate| krate.publish && &krate.name == *name)
                })
                .collect();
            assert!(
                skipped.is_empty(),
                "{RELEASE} `{PUBLISH_JOB}` excludes the public crates {skipped:?} from `cargo \
                 publish --workspace`; publish them, or mark them `publish = false`"
            );
            return;
        }
    };
    let public: BTreeSet<&str> = crates
        .iter()
        .filter(|krate| krate.publish)
        .map(|krate| krate.name.as_str())
        .collect();
    let listed_set: BTreeSet<&str> = listed.iter().map(String::as_str).collect();
    assert_eq!(
        listed_set, public,
        "{RELEASE} `{PUBLISH_JOB}` must publish exactly the crates without `publish = false`: \
         add a new public crate to the publish list, or mark an internal one `publish = false`"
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
                    "{} is published but depends on {dep}, which is `publish = false`; publish \
                     {dep} too, or drop the dependency",
                    krate.name
                );
            };
            assert!(
                *dep_position < position[krate.name.as_str()],
                "{RELEASE} `{PUBLISH_JOB}` publishes {} before its dependency {dep}: move {dep} \
                 earlier; crates.io must have it first",
                krate.name
            );
        }
    }
}

#[test]
fn release_publish_is_rerunnable_and_uses_trusted_publishing() {
    let release = workflow(RELEASE);
    let publish = workflow_job(&release, PUBLISH_JOB, RELEASE);
    let mut problems = Vec::new();
    if !job_script(publish).contains(CRATES_IO_INDEX) {
        problems.push(format!(
            "it never reads {CRATES_IO_INDEX}: skip a crate whose version is already published, \
             so a rerun after a partial publish finishes the rest"
        ));
    }
    if steps_using(&release, TRUSTED_PUBLISHING_ACTION)
        .iter()
        .all(|(job, _)| *job != PUBLISH_JOB)
    {
        problems.push(format!(
            "it has no `{TRUSTED_PUBLISHING_ACTION}` step: publish with a short-lived trusted \
             publishing token, not a stored one"
        ));
    }
    if publish.str_at("environment") != Some(RELEASE_ENVIRONMENT) {
        problems.push(format!(
            "it must run in `environment: {RELEASE_ENVIRONMENT}`, the environment the crates.io \
             trusted publishers name"
        ));
    }
    fail_unless(
        problems,
        &format!("{RELEASE} `{PUBLISH_JOB}` publishes to crates.io; see AGENTS.md `## Releases`."),
    );
}

#[test]
fn publish_plan_reads_loops_single_crates_and_the_workspace() {
    let looped = "for crate in a b; do\n  cargo publish --locked -p \"$crate\"\ndone";
    assert_eq!(
        publish_plan(looped),
        Some(PublishPlan::Crates(vec!["a".into(), "b".into()]))
    );
    let single = "cargo publish -p a\ncargo publish --package=b --locked";
    assert_eq!(
        publish_plan(single),
        Some(PublishPlan::Crates(vec!["a".into(), "b".into()]))
    );
    assert_eq!(
        publish_plan("cargo publish --workspace --exclude c --locked"),
        Some(PublishPlan::Workspace {
            excluded: vec!["c".into()]
        })
    );
    assert_eq!(publish_plan("cargo build"), None);
}

/// Hardening every workflow keeps: actions pinned to a commit with its version in a comment,
/// container images pinned by digest, no persisted checkout token, a timeout on every job,
/// explicit permissions, and no build cache where a tag is built.
fn hardening_problems(file: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let at = format!("{file}:{}", index + 1);
        let trimmed = line.trim_start().trim_start_matches("- ");
        if let Some(uses) = trimmed.strip_prefix("uses:") {
            let (reference, comment) = uses.split_once(" #").unwrap_or((uses, ""));
            let reference = reference.trim();
            let pinned = reference.starts_with("./")
                || reference.split_once('@').is_some_and(|(_, sha)| {
                    sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit())
                });
            if !pinned || (!reference.starts_with("./") && comment.trim().is_empty()) {
                problems.push(format!(
                    "{at}: `uses: {reference}` must pin a full commit SHA with the version in a \
                     comment (`@<sha> # vX.Y.Z`); resolve it with `git ls-remote`"
                ));
            }
        }
        if line.contains("docker run") && !line.contains("@sha256:") {
            problems.push(format!(
                "{at}: `docker run` must pin its image by `@sha256:` digest"
            ));
        }
    }
    let workflow = yaml_lite::parse(text);
    if workflow.get("permissions").is_none() {
        problems.push(format!(
            "{file} sets no top-level `permissions:`; grant `contents: read` or `{{}}`"
        ));
    }
    for (job, step) in steps_using(&workflow, CHECKOUT_ACTION) {
        if step_input(step, "persist-credentials") != Some("false") {
            problems.push(format!(
                "{file} `{job}`: `{CHECKOUT_ACTION}` must set `persist-credentials: false`"
            ));
        }
    }
    let tag_built = file == RELEASE;
    for (job, step) in steps_using(&workflow, CACHE_ACTION) {
        if tag_built
            || !step
                .str_at("if")
                .is_some_and(|cond| cond.contains("refs/tags/"))
        {
            problems.push(format!(
                "{file} `{job}`: `{CACHE_ACTION}` must not run where a tag is built (cache \
                 poisoning); drop it from {RELEASE} and guard it with \
                 `if: ${{{{ !startsWith(github.ref, 'refs/tags/') }}}}` in {CI}"
            ));
        }
    }
    for (id, job) in workflow.get("jobs").map(Yaml::entries).unwrap_or_default() {
        let reusable = job.get("uses").is_some();
        if !reusable && job.get("timeout-minutes").is_none() {
            problems.push(format!(
                "{file} `{id}` has no `timeout-minutes`; set two to three times its usual runtime"
            ));
        }
        if file == RELEASE && job.get("permissions").is_none() {
            problems.push(format!(
                "{file} `{id}` has no `permissions:`; {RELEASE} grants nothing at the top, so \
                 each job names what it needs"
            ));
        }
    }
    if file == RELEASE && workflow.str_at("permissions") != Some("{}") {
        problems.push(format!("{file} must set `permissions: {{}}` at the top"));
    }
    problems
}

#[test]
fn workflows_are_hardened() {
    let problems = workflow_files()
        .expect("list workflows")
        .iter()
        .flat_map(|file| {
            let text = read_rel(file).unwrap_or_else(|error| panic!("read {file}: {error}"));
            hardening_problems(file, &text)
        })
        .collect();
    fail_unless(
        problems,
        "Workflows run with repository credentials; zizmor in CI checks the rest.",
    );
}

#[test]
fn hardening_flags_tags_tokens_caches_and_missing_timeouts() {
    let workflow = "permissions:\n  contents: read\njobs:\n  a:\n    steps:\n      \
                    - uses: actions/checkout@v7\n      - uses: Swatinem/rust-cache@v2\n      \
                    - run: docker run --rm img:1\n  b:\n    timeout-minutes: 5\n    steps:\n      \
                    - uses: actions/checkout@0123456789abcdef0123456789abcdef01234567 # v7.0.1\n        \
                    with:\n          persist-credentials: false\n";
    let problems = hardening_problems(CI, workflow);
    for expected in [
        ":6: `uses: actions/checkout@v7`",
        ":7: `uses: Swatinem/rust-cache@v2`",
        ":8: `docker run`",
        "`a`: `actions/checkout` must set `persist-credentials: false`",
        "`a`: `Swatinem/rust-cache` must not run",
        "`a` has no `timeout-minutes`",
    ] {
        assert!(
            problems.iter().any(|problem| problem.contains(expected)),
            "missing {expected:?} in {problems:#?}"
        );
    }
    assert_eq!(problems.len(), 6, "{problems:#?}");
}
