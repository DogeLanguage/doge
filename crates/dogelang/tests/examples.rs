//! Every `examples/*.doge` with a `.out`, and every project example, is its own
//! test case on each engine (`compiled::<name>`, `interp::<name>`), so one
//! example runs with `cargo test -p dogelang --test examples -- <name>`. Each
//! must exit 0 with stdout matching the committed output byte for byte, so the
//! two engines never drift apart. `DOGE_BLESS=1` instead runs both engines,
//! requires them to agree, and rewrites the expected output.

mod engines;

use std::path::{Path, PathBuf};

use engines::{first_difference, run, scratch_dir, Engine, Invocation};
use libtest_mimic::{Arguments, Failed, Trial};

const BLESS_ENV: &str = "DOGE_BLESS";

#[derive(Clone)]
struct Example {
    name: String,
    /// `None` for a project: a bare `doge bark` from inside it.
    script: Option<PathBuf>,
    /// Where it runs; `None` means a fresh scratch dir per engine.
    cwd: Option<PathBuf>,
    expected: PathBuf,
}

fn examples() -> Vec<Example> {
    let dir = engines::repo_root().join("examples");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("examples directory should exist") {
        let path = entry.expect("readable dir entry").path();
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("example names are UTF-8")
            .to_string();
        if path.extension().is_some_and(|ext| ext == "doge") {
            let expected = path.with_extension("out");
            if expected.exists() {
                found.push(Example {
                    name: stem,
                    script: Some(path),
                    cwd: None,
                    expected,
                });
            }
        } else if path.join("doge.toml").is_file() && path.join("expected.out").is_file() {
            found.push(Example {
                name: format!("project_{stem}"),
                script: None,
                expected: path.join("expected.out"),
                cwd: Some(path),
            });
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    assert!(
        found.iter().any(|example| example.script.is_some()),
        "no runnable examples with .out files were found in {}",
        dir.display()
    );
    assert!(
        found.iter().any(|example| example.script.is_none()),
        "no runnable project examples (a dir with doge.toml and expected.out) in {}",
        dir.display()
    );
    found
}

fn outcome(engine: Engine, example: &Example) -> Result<engines::Outcome, Failed> {
    let cwd = match &example.cwd {
        Some(dir) => dir.clone(),
        None => scratch_dir(&["examples", engine.name(), &example.name]),
    };
    let invocation = Invocation {
        script: example.script.as_deref(),
        ..Invocation::default()
    };
    let outcome = run(engine, &cwd, &invocation)?;
    if !outcome.success() {
        return Err(format!(
            "{} should run cleanly on the {} engine\n{}",
            example.name,
            engine.name(),
            outcome.render()
        )
        .into());
    }
    Ok(outcome)
}

fn check(engine: Engine, example: &Example) -> Result<(), Failed> {
    let expected = read(&example.expected)?;
    let outcome = outcome(engine, example)?;
    if outcome.stdout == expected {
        return Ok(());
    }
    Err(format!(
        "{} stdout on the {} engine does not match {}\n{}\n\
         (once both engines print what you intend, rewrite it with {BLESS_ENV}=1)",
        example.name,
        engine.name(),
        example.expected.display(),
        first_difference(&expected, &outcome.stdout)
    )
    .into())
}

fn bless(example: &Example) -> Result<(), Failed> {
    let compiled = outcome(Engine::Compiled, example)?;
    let interpreted = outcome(Engine::Interpreted, example)?;
    if compiled.stdout != interpreted.stdout {
        return Err(format!(
            "{}: the engines disagree, so there is nothing to bless\n{}",
            example.name,
            first_difference(&compiled.stdout, &interpreted.stdout)
        )
        .into());
    }
    if read(&example.expected)? != compiled.stdout {
        std::fs::write(&example.expected, &compiled.stdout)
            .map_err(|err| format!("could not write {}: {err}", example.expected.display()))?;
    }
    Ok(())
}

fn read(path: &Path) -> Result<String, Failed> {
    std::fs::read_to_string(path)
        .map_err(|err| format!("could not read {}: {err}", path.display()).into())
}

fn main() {
    let args = Arguments::from_args();
    let blessing = std::env::var_os(BLESS_ENV).is_some_and(|value| value == "1");
    let mut trials = Vec::new();
    for example in examples() {
        if blessing {
            let name = format!("bless::{}", example.name);
            trials.push(Trial::test(name, move || bless(&example)));
            continue;
        }
        for engine in Engine::BOTH {
            let example = example.clone();
            let name = format!("{}::{}", engine.name(), example.name);
            trials.push(Trial::test(name, move || check(engine, &example)));
        }
    }
    libtest_mimic::run(&args, trials).exit();
}
