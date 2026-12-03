//! Runs a Doge program through `doge bark` on either engine and captures what a
//! user would see, for the examples, parity, and differential suites.

// Each suite uses a different subset of these helpers.
#![allow(dead_code)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Long enough for a cold rustc build of the shared runtime on a slow CI runner.
const RUN_TIMEOUT: Duration = Duration::from_secs(600);
const POLL: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Engine {
    Compiled,
    Interpreted,
}

impl Engine {
    pub const BOTH: [Engine; 2] = [Engine::Compiled, Engine::Interpreted];

    pub fn name(self) -> &'static str {
        match self {
            Engine::Compiled => "compiled",
            Engine::Interpreted => "interp",
        }
    }

    fn bark(self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_doge"));
        cmd.arg("bark");
        match self {
            Engine::Compiled => cmd
                .env("DOGE_CACHE_DIR", cache_dir())
                .env_remove("DOGE_INTERP"),
            Engine::Interpreted => cmd.env("DOGE_INTERP", "1"),
        };
        cmd
    }
}

/// Shared with the CLI tests, so the runtime compiles once per target dir.
pub fn cache_dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/doge-cache"))
}

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// A fresh, empty scratch directory under the test target dir.
pub fn scratch_dir(parts: &[&str]) -> PathBuf {
    let dir = parts
        .iter()
        .fold(PathBuf::from(env!("CARGO_TARGET_TMPDIR")), |dir, part| {
            dir.join(part)
        });
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir should be creatable");
    dir
}

#[derive(Default)]
pub struct Invocation<'a> {
    /// `None` runs a bare `doge bark` (a project's manifest entry).
    pub script: Option<&'a Path>,
    pub args: &'a [String],
    pub stdin: Option<&'a [u8]>,
}

#[derive(PartialEq, Eq)]
pub struct Outcome {
    pub stdout: String,
    pub stderr: String,
    /// `None` when a signal killed the process.
    pub code: Option<i32>,
}

impl Outcome {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    pub fn render(&self) -> String {
        format!(
            "exit: {:?}\n--- stdout ---\n{}--- stderr ---\n{}",
            self.code, self.stdout, self.stderr
        )
    }
}

pub fn run(engine: Engine, cwd: &Path, invocation: &Invocation) -> Result<Outcome, String> {
    let mut cmd = engine.bark();
    if let Some(script) = invocation.script {
        cmd.arg(script);
    }
    cmd.args(invocation.args)
        .current_dir(cwd)
        .stdin(if invocation.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("could not start doge: {err}"))?;
    if let Some(input) = invocation.stdin {
        let mut pipe = child.stdin.take().expect("stdin was piped");
        let input = input.to_vec();
        std::thread::spawn(move || {
            let _ = pipe.write_all(&input);
        });
    }
    let stdout = drain(child.stdout.take().expect("stdout was piped"));
    let stderr = drain(child.stderr.take().expect("stderr was piped"));
    let code = wait(&mut child, engine)?;
    Ok(Outcome {
        stdout: lossy(stdout),
        stderr: lossy(stderr),
        code,
    })
}

fn wait(child: &mut Child, engine: Engine) -> Result<Option<i32>, String> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code()),
            Ok(None) if started.elapsed() > RUN_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "the {} run did not finish within {RUN_TIMEOUT:?}",
                    engine.name()
                ));
            }
            Ok(None) => std::thread::sleep(POLL),
            Err(err) => return Err(format!("could not wait for doge: {err}")),
        }
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}

fn lossy(reader: std::thread::JoinHandle<Vec<u8>>) -> String {
    let bytes = reader.join().unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Where two labelled texts first part ways, line by line; `None` when they are equal.
pub fn first_difference(left: (&str, &str), right: (&str, &str)) -> Option<String> {
    if left.1 == right.1 {
        return None;
    }
    let left_lines: Vec<&str> = left.1.lines().collect();
    let right_lines: Vec<&str> = right.1.lines().collect();
    let shown =
        |line: Option<&&str>| line.map_or("<no line>".to_string(), |line| format!("{line:?}"));
    let at = (0..left_lines.len().max(right_lines.len()))
        .find(|&at| left_lines.get(at) != right_lines.get(at));
    Some(match at {
        None => "they differ only in line endings or a trailing newline".to_string(),
        Some(at) => format!(
            "first difference at line {}:\n  {}: {}\n  {}: {}",
            at + 1,
            left.0,
            shown(left_lines.get(at)),
            right.0,
            shown(right_lines.get(at))
        ),
    })
}
