//! `doge new <name>` creates a project directory; `doge init [path]` makes an
//! existing directory a project without overwriting anything in it. Both start
//! a git repository when git is installed and the project is not already in one.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use doge_compiler::MANIFEST_NAME;

use crate::args::Parsed;
use crate::commands::NAME;
use crate::{style, Outcome, EXIT_FAILURE, EXIT_OK};

const GITIGNORE: &str = ".gitignore";
const README: &str = "README.md";
const SAMPLE_MODULE: &str = "greeting";
const FALLBACK_NAME: &str = "my_app";

pub fn run_new(parsed: Parsed) -> Outcome {
    let name = parsed
        .operand(0)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    valid_name(&name, |suggestion| format!("try doge new {suggestion}"))?;
    let dir = Path::new(&name);
    if dir.exists() {
        return Err(failure(&format!(
            "very exists. much occupied.\n\n  {name} already exists, and doge won't overwrite it.\n\n\
             such fix: pick a new name, or run doge init {name} to make it a project"
        )));
    }
    std::fs::create_dir_all(dir).map_err(|err| disk(dir, &err))?;
    scaffold(dir, &name)?;
    start_repository(dir, Path::new("."));
    style::emit(&format!(
        "such new: created {name}/, now cd {name} && doge bark\n"
    ));
    Ok(ExitCode::from(EXIT_OK))
}

pub fn run_init(parsed: Parsed) -> Outcome {
    let dir = parsed
        .operand(0)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let name = match parsed.text(&NAME).map_err(|usage| usage.report())? {
        Some(name) => name,
        None => directory_name(&dir),
    };
    valid_name(&name, |suggestion| {
        format!("name the package, like doge init --name {suggestion}")
    })?;
    if dir.join(MANIFEST_NAME).exists() {
        return Err(failure(&format!(
            "very project. much exists.\n\n  {} already has a {MANIFEST_NAME}\n\n\
             such fix: it is a project already; edit {MANIFEST_NAME} to change it",
            dir.display()
        )));
    }
    std::fs::create_dir_all(&dir).map_err(|err| disk(&dir, &err))?;
    scaffold(&dir, &name)?;
    start_repository(&dir, &dir);
    let here = std::env::current_dir()
        .and_then(std::fs::canonicalize)
        .is_ok_and(|cwd| std::fs::canonicalize(&dir).is_ok_and(|dir| dir == cwd));
    let next = if here {
        "doge bark".to_string()
    } else {
        format!("cd {} && doge bark", dir.display())
    };
    style::emit(&format!(
        "such init: {} is now the project {name}, now {next}\n",
        dir.display()
    ));
    Ok(ExitCode::from(EXIT_OK))
}

/// The last component of the directory's full path, as text.
fn directory_name(dir: &Path) -> String {
    std::fs::canonicalize(dir)
        .unwrap_or_else(|_| dir.to_path_buf())
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Enforces the manifest's package-name rule, so a name can neither escape the
/// current directory nor read as an option.
fn valid_name(name: &str, fix: impl Fn(&str) -> String) -> Result<(), ExitCode> {
    doge_compiler::check_package_name(name).map_err(|why| {
        failure(&format!(
            "very name. much invalid.\n\n  {why}\n\nsuch fix: {}",
            fix(&suggested_name(name))
        ))
    })
}

/// The closest valid name: the allowed characters, from the first letter on.
fn suggested_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .skip_while(|c| !c.is_ascii_alphabetic())
        .collect();
    if kept.is_empty() {
        FALLBACK_NAME.to_string()
    } else {
        kept
    }
}

/// Writes the manifest, README, `.gitignore` entries, and the sample program with
/// its module and test; never replaces a file that exists. The sample is written
/// only when none of its three files exist, so it never mixes with other code.
fn scaffold(dir: &Path, name: &str) -> Result<(), ExitCode> {
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nentry = \"main.doge\"\n\n[dependencies]\n"
    );
    write_new(dir, MANIFEST_NAME, &manifest)?;
    let sample = sample_files(name);
    if sample.iter().all(|(file, _)| !dir.join(file).exists()) {
        for (file, contents) in &sample {
            write_new(dir, file, contents)?;
        }
    }
    if !dir.join(README).exists() {
        write_new(dir, README, &readme(name))?;
    }
    add_ignores(dir, &[format!("/{name}"), format!("/{name}.exe")])
}

fn sample_files(name: &str) -> [(String, String); 3] {
    [
        (
            "main.doge".to_string(),
            format!("so {SAMPLE_MODULE}\n\nbark {SAMPLE_MODULE}.hello(\"{name}\")\n\nwow\n"),
        ),
        (
            format!("{SAMPLE_MODULE}.doge"),
            "# A module holds definitions only; main.doge and the tests import it.\n\n\
             such hello much who:\n    return \"much hello from {who}. very wow.\"\nwow\n\nwow\n"
                .to_string(),
        ),
        (
            format!("test_{SAMPLE_MODULE}.doge"),
            format!(
                "so {SAMPLE_MODULE}\n\nsuch test_hello_names_who:\n    \
                 amaze {SAMPLE_MODULE}.hello(\"{name}\") == \"much hello from {name}. very wow.\"\nwow\n\nwow\n"
            ),
        ),
    ]
}

fn readme(name: &str) -> String {
    format!(
        "# {name}\n\nA [Doge](https://github.com/DogeLanguage/doge) project.\n\n\
         ```sh\ndoge bark    # run main.doge\ndoge test    # run the tests in test_*.doge\n\
         doge build   # build the native binary ./{name}\n```\n"
    )
}

/// Adds each line `.gitignore` lacks, creating the file when there is none.
fn add_ignores(dir: &Path, lines: &[String]) -> Result<(), ExitCode> {
    let path = dir.join(GITIGNORE);
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let missing: Vec<&String> = lines
        .iter()
        .filter(|line| !existing.lines().any(|have| have.trim() == line.as_str()))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let mut text = existing;
    if text.is_empty() {
        text.push_str("# the binary doge build drops here\n");
    } else if !text.ends_with('\n') {
        text.push('\n');
    }
    for line in missing {
        text.push_str(line);
        text.push('\n');
    }
    std::fs::write(&path, text).map_err(|err| disk(&path, &err))
}

fn write_new(dir: &Path, file: &str, contents: &str) -> Result<(), ExitCode> {
    let path = dir.join(file);
    std::fs::write(&path, contents).map_err(|err| disk(&path, &err))
}

/// `git init` in `dir` when git runs and `probe` is not inside a work tree;
/// silently nothing otherwise, as the project works without it.
fn start_repository(dir: &Path, probe: &Path) {
    let inside = Command::new("git")
        .arg("-C")
        .arg(probe)
        .args(["rev-parse", "--is-inside-work-tree"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !matches!(inside, Ok(status) if !status.success()) {
        return;
    }
    let _ = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["init", "--quiet"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn disk(path: &Path, err: &std::io::Error) -> ExitCode {
    failure(&crate::paths::file_problem("write", path, err))
}

fn failure(report: &str) -> ExitCode {
    style::eprint_report(report);
    ExitCode::from(EXIT_FAILURE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggested_name_is_always_valid() {
        for (given, suggested) in [
            ("9lives", "lives"),
            ("-x", "x"),
            ("../escaped", "escaped"),
            ("has space", "hasspace"),
            ("123", FALLBACK_NAME),
            ("", FALLBACK_NAME),
        ] {
            assert_eq!(suggested_name(given), suggested, "{given}");
            assert!(doge_compiler::check_package_name(suggested).is_ok());
        }
    }

    #[test]
    fn the_sample_uses_the_name_literally() {
        let [main, module, test] = sample_files("demo");
        assert!(main.1.contains("greeting.hello(\"demo\")"));
        assert!(module.1.contains("\"much hello from {who}. very wow.\""));
        assert!(test.1.contains("== \"much hello from demo. very wow.\""));
    }
}
