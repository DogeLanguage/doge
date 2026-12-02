//! Every `examples/*.doge` with a `.out`, and every project example, runs under
//! both engines: the compiled binary and the tree-walking interpreter (the
//! `DOGE_INTERP` harness on `doge bark`). Each stdout must match the committed
//! output byte for byte, so the two engines never drift apart.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Copy)]
enum Engine {
    Compiled,
    Interpreted,
}

impl Engine {
    /// A scratch working directory for the examples, so one that touches files
    /// (`io.doge`) does so on a relative path here instead of the source tree. Named
    /// per engine so the compiled and interpreted suites never collide on a file.
    fn run_cwd(self) -> PathBuf {
        match self {
            Engine::Compiled => {
                PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/compiled-cwd"))
            }
            Engine::Interpreted => {
                PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/interp-cwd"))
            }
        }
    }

    fn bark(self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_doge"));
        cmd.arg("bark").stdin(Stdio::null());
        match self {
            Engine::Compiled => cmd.env("DOGE_CACHE_DIR", cache_dir()),
            Engine::Interpreted => cmd.env("DOGE_INTERP", "1"),
        };
        cmd
    }

    fn running(self) -> &'static str {
        match self {
            Engine::Compiled => "",
            Engine::Interpreted => " under the interpreter",
        }
    }

    fn stdout_label(self) -> &'static str {
        match self {
            Engine::Compiled => "stdout",
            Engine::Interpreted => "interpreted stdout",
        }
    }
}

fn examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
}

fn cache_dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/doge-cache"))
}

fn assert_matches(engine: Engine, mut cmd: Command, subject: &Path, out: &Path, out_name: &str) {
    let expected = std::fs::read_to_string(out)
        .unwrap_or_else(|_| panic!("readable {out_name} file at {}", out.display()));
    let output = cmd.output().expect("the doge binary should run");

    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{} should run cleanly{}, exit={:?}\nstderr:\n{stderr}",
        subject.display(),
        engine.running(),
        output.status.code(),
    );
    assert_eq!(
        stdout,
        expected,
        "{} {} should match its {out_name}",
        subject.display(),
        engine.stdout_label(),
    );
}

fn run_suite(engine: Engine) {
    let cwd = engine.run_cwd();
    std::fs::create_dir_all(&cwd).expect("scratch cwd should be creatable");
    let mut ran = 0;
    for entry in std::fs::read_dir(examples_dir()).expect("examples directory should exist") {
        let doge = entry.expect("readable dir entry").path();
        if doge.extension().and_then(|e| e.to_str()) != Some("doge") {
            continue;
        }
        let out = doge.with_extension("out");
        if !out.exists() {
            continue;
        }
        ran += 1;

        let mut cmd = engine.bark();
        cmd.arg(&doge).current_dir(&cwd);
        assert_matches(engine, cmd, &doge, &out, ".out");
    }
    assert!(ran > 0, "no runnable examples with .out files were found");
}

/// Project examples: a subdirectory with a `doge.toml` and an `expected.out`.
/// Each is run via a bare `doge bark` from inside the project, so its manifest
/// entry and declared dependencies are resolved exactly as a user's would be.
fn run_projects(engine: Engine) {
    let mut ran = 0;
    for entry in std::fs::read_dir(examples_dir()).expect("examples directory should exist") {
        let project = entry.expect("readable dir entry").path();
        if !project.is_dir() || !project.join("doge.toml").is_file() {
            continue;
        }
        let out = project.join("expected.out");
        if !out.exists() {
            continue;
        }
        ran += 1;

        let mut cmd = engine.bark();
        cmd.current_dir(&project);
        assert_matches(engine, cmd, &project, &out, "expected.out");
    }
    assert!(ran > 0, "no runnable project examples were found");
}

#[test]
fn examples_with_expected_output_run_and_match() {
    run_suite(Engine::Compiled);
}

#[test]
fn examples_run_identically_under_the_interpreter() {
    run_suite(Engine::Interpreted);
}

#[test]
fn project_examples_run_and_match() {
    run_projects(Engine::Compiled);
}

#[test]
fn project_examples_run_identically_under_the_interpreter() {
    run_projects(Engine::Interpreted);
}
