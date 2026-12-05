//! Engine parity: every case under `tests/parity/cases/` runs through the
//! compiled engine and the interpreter, which must agree on stdout, stderr, and
//! the exit code, failing programs included. A case is `<name>.doge`, or a
//! directory `<name>/` whose entry is `main.doge` (for modules). Beside the
//! entry, `<stem>.stdin` is fed to stdin and `<stem>.args` holds one script
//! argument per line, and `<stem>.stdout` and `<stem>.stderr`, when present, are
//! what both engines must print (`DOGE_BLESS=1` rewrites them from the compiled
//! engine).
//!
//! A known divergence carries a `# parity: diverges <audit id>: <why>` line at the
//! top of its entry. Such a case passes while the engines differ and fails once
//! they agree, so the fix that closes the gap also deletes that one line.

#[path = "../engines/mod.rs"]
mod engines;

use std::path::{Path, PathBuf};

use engines::{first_difference, run, scratch_dir, Engine, Invocation, Outcome};
use libtest_mimic::{Arguments, Failed, Trial};

const DIVERGES_MARKER: &str = "# parity: diverges ";
const BLESS_ENV: &str = "DOGE_BLESS";

struct Case {
    name: String,
    entry: PathBuf,
    /// The case directory holding the entry and its modules; `None` for a single file.
    module_dir: Option<PathBuf>,
    /// The audit id and reason from the divergence marker, if any.
    diverges: Option<String>,
}

fn cases() -> Vec<Case> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("parity")
        .join("cases");
    let mut cases = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("parity cases directory should exist") {
        let path = entry.expect("readable dir entry").path();
        let (entry, module_dir) = if path.is_dir() {
            (path.join("main.doge"), Some(path.clone()))
        } else if path.extension().is_some_and(|ext| ext == "doge") {
            (path.clone(), None)
        } else {
            continue;
        };
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("case names are UTF-8")
            .to_string();
        let source = std::fs::read_to_string(&entry)
            .unwrap_or_else(|err| panic!("parity case {name} needs {}: {err}", entry.display()));
        let diverges = source
            .lines()
            .take_while(|line| line.starts_with('#'))
            .find_map(|line| line.strip_prefix(DIVERGES_MARKER))
            .map(str::to_string);
        cases.push(Case {
            name,
            entry,
            module_dir,
            diverges,
        });
    }
    cases.sort_by(|a, b| a.name.cmp(&b.name));
    assert!(!cases.is_empty(), "no parity cases in {}", dir.display());
    cases
}

fn sidecar(entry: &Path, ext: &str) -> Result<Option<Vec<u8>>, Failed> {
    let path = entry.with_extension(ext);
    if !path.exists() {
        return Ok(None);
    }
    std::fs::read(&path)
        .map(Some)
        .map_err(|err| format!("could not read {}: {err}", path.display()).into())
}

fn outcome(engine: Engine, case: &Case) -> Result<Outcome, Failed> {
    let stdin = sidecar(&case.entry, "stdin")?;
    let args: Vec<String> = sidecar(&case.entry, "args")?
        .map(|bytes| {
            String::from_utf8_lossy(&bytes)
                .lines()
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let sources = scratch_dir(&["parity", engine.name(), &case.name]);
    copy_case(case, &sources)?;
    let script = PathBuf::from(
        case.entry
            .file_name()
            .expect("a case entry has a file name"),
    );
    let invocation = Invocation {
        script: Some(&script),
        args: &args,
        stdin: stdin.as_deref(),
    };
    Ok(run(engine, &sources, &invocation)?)
}

/// Each engine runs its own copy of the case, so a case that writes files never
/// sees the other engine's output, and both report the same relative path.
fn copy_case(case: &Case, to: &Path) -> Result<(), Failed> {
    let files = match &case.module_dir {
        None => vec![case.entry.clone()],
        Some(dir) => std::fs::read_dir(dir)
            .map_err(|err| format!("could not list {}: {err}", dir.display()))?
            .filter_map(|item| item.ok().map(|item| item.path()))
            .filter(|path| path.is_file())
            .collect(),
    };
    for file in files {
        let dest = to.join(file.file_name().expect("a listed file has a name"));
        std::fs::copy(&file, &dest)
            .map_err(|err| format!("could not copy {}: {err}", file.display()))?;
    }
    Ok(())
}

fn compare(compiled: &Outcome, interpreted: &Outcome) -> Option<String> {
    if compiled == interpreted {
        return None;
    }
    let mut parts = Vec::new();
    if compiled.code != interpreted.code {
        parts.push(format!(
            "exit code: compiled {:?}, interp {:?}",
            compiled.code, interpreted.code
        ));
    }
    for (stream, left, right) in [
        ("stdout", &compiled.stdout, &interpreted.stdout),
        ("stderr", &compiled.stderr, &interpreted.stderr),
    ] {
        if let Some(difference) = first_difference(("compiled", left), ("interp", right)) {
            parts.push(format!("{stream}: {difference}"));
        }
    }
    Some(parts.join("\n"))
}

/// The output a case pins in its `.stdout` or `.stderr` file, when it has one; blessing
/// rewrites it.
fn expected(case: &Case, stream: &str, compiled: &str) -> Result<(), Failed> {
    let path = case.entry.with_extension(stream);
    if std::env::var_os(BLESS_ENV).is_some() && path.exists() {
        std::fs::write(&path, compiled)
            .map_err(|err| format!("could not write {}: {err}", path.display()))?;
    }
    let Some(pinned) = sidecar(&case.entry, stream)? else {
        return Ok(());
    };
    match first_difference(
        ("expected", &String::from_utf8_lossy(&pinned)),
        ("compiled", compiled),
    ) {
        None => Ok(()),
        Some(difference) => Err(format!(
            "{}: {stream} differs from {} ({BLESS_ENV}=1 rewrites it)\n{difference}",
            case.name,
            path.display()
        )
        .into()),
    }
}

fn check(case: &Case) -> Result<(), Failed> {
    let compiled = outcome(Engine::Compiled, case)?;
    let interpreted = outcome(Engine::Interpreted, case)?;
    expected(case, "stdout", &compiled.stdout)?;
    expected(case, "stderr", &compiled.stderr)?;
    match (compare(&compiled, &interpreted), &case.diverges) {
        (None, None) | (Some(_), Some(_)) => Ok(()),
        (Some(difference), None) => Err(format!(
            "{}: the engines disagree\n{difference}\n\n=== compiled ===\n{}\n=== interp ===\n{}",
            case.name,
            compiled.render(),
            interpreted.render()
        )
        .into()),
        (None, Some(reason)) => Err(format!(
            "{}: the engines now agree, so the known divergence ({reason}) is fixed: delete \
             the `{DIVERGES_MARKER}` line from {} so parity stays required",
            case.name,
            case.entry.display()
        )
        .into()),
    }
}

fn main() {
    let args = Arguments::from_args();
    let trials = cases()
        .into_iter()
        .map(|case| Trial::test(case.name.clone(), move || check(&case)))
        .collect();
    libtest_mimic::run(&args, trials).exit();
}
