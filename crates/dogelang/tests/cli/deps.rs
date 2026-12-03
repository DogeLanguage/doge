//! Git dependencies against a local `file://` repository: `doge.lock` pins the
//! commit even with an empty cache, `doge update` moves the pin, a dependency the
//! manifest drops loses its pin, and `--locked` refuses any lock change. The
//! interpreter runs the programs, so no script is compiled.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::common::doge;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=doge", "-c", "user.email=doge@example.com"])
        .args(args)
        .status()
        .expect("git should run");
    assert!(status.success(), "git {args:?} failed");
}

fn head(dir: &Path) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("git should run");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Commits a `lib` package whose `answer()` returns `value`.
fn commit_answer(lib: &Path, value: u32) -> String {
    std::fs::write(
        lib.join("main.doge"),
        format!("such answer:\n    return {value}\nwow\nwow\n"),
    )
    .expect("write the lib entry");
    git(lib, &["add", "."]);
    git(
        lib,
        &["commit", "--quiet", "-m", &format!("answer {value}")],
    );
    head(lib)
}

struct Fixture {
    app: PathBuf,
    lib: PathBuf,
    root: PathBuf,
}

impl Fixture {
    /// `name` keeps tests that run in parallel apart.
    fn new(name: &str) -> Fixture {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("git-deps")
            .join(name);
        let _ = std::fs::remove_dir_all(&root);
        let lib = root.join("lib");
        let app = root.join("app");
        std::fs::create_dir_all(&lib).expect("create the lib repo");
        std::fs::create_dir_all(&app).expect("create the app");
        git(&lib, &["init", "--quiet"]);
        git(&lib, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        std::fs::write(lib.join("doge.toml"), "[package]\nname = \"lib\"\n").expect("lib manifest");
        let fixture = Fixture { app, lib, root };
        fixture.depend(true);
        std::fs::write(
            fixture.app.join("main.doge"),
            "so lib\nbark lib.answer()\nwow\n",
        )
        .expect("app entry");
        fixture
    }

    fn depend(&self, on_lib: bool) {
        let dependency = if on_lib {
            format!(
                "lib = {{ git = \"file://{}\", branch = \"main\" }}\n",
                self.lib.display()
            )
        } else {
            String::new()
        };
        std::fs::write(
            self.app.join("doge.toml"),
            format!("[package]\nname = \"app\"\n\n[dependencies]\n{dependency}"),
        )
        .expect("app manifest");
    }

    fn doge(&self, cache: &str, args: &[&str]) -> Output {
        doge()
            .args(args)
            .current_dir(&self.app)
            .env("DOGE_CACHE_DIR", self.root.join(cache))
            .env("DOGE_INTERP", "1")
            .output()
            .expect("the doge binary should run")
    }

    fn lock(&self) -> String {
        std::fs::read_to_string(self.app.join("doge.lock")).unwrap_or_default()
    }
}

fn stdout(output: &Output) -> String {
    assert!(
        output.status.success(),
        "doge failed, stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn failure(output: &Output) -> String {
    assert_eq!(output.status.code(), Some(1), "doge should fail");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn the_lock_pins_git_dependencies_until_doge_update() {
    let fixture = Fixture::new("pin");
    let first = commit_answer(&fixture.lib, 1);

    assert_eq!(stdout(&fixture.doge("cache-a", &["bark"])), "1\n");
    assert!(fixture.lock().contains(&first), "{}", fixture.lock());

    let second = commit_answer(&fixture.lib, 2);
    let pinned = fixture.lock();
    assert_eq!(
        stdout(&fixture.doge("cache-b", &["bark"])),
        "1\n",
        "an empty cache still checks out the pinned commit"
    );
    assert_eq!(fixture.lock(), pinned, "the branch is not re-resolved");
    assert_eq!(
        stdout(&fixture.doge("cache-a", &["bark", "--locked"])),
        "1\n"
    );

    let updated = stdout(&fixture.doge("cache-a", &["update"]));
    assert_eq!(
        updated,
        format!(
            "such update: file://{} (main) {} -> {}\n",
            fixture.lib.display(),
            &first[..12],
            &second[..12]
        )
    );
    assert!(fixture.lock().contains(&second), "{}", fixture.lock());
    assert_eq!(stdout(&fixture.doge("cache-b", &["bark"])), "2\n");
    assert_eq!(
        stdout(&fixture.doge("cache-b", &["update", "lib"])),
        "such update: doge.lock is already current\n"
    );
}

#[test]
fn locked_refuses_a_missing_pin_and_a_stale_one() {
    let fixture = Fixture::new("locked");
    commit_answer(&fixture.lib, 1);

    let missing = failure(&fixture.doge("cache-a", &["check", "--locked"]));
    assert!(missing.starts_with("very lock. much stale."), "{missing}");
    assert!(
        missing.contains("doge.lock has no commit for file://"),
        "{missing}"
    );
    assert!(
        missing.contains(
            "such fix: run doge update (or build without --locked), then commit doge.lock"
        ),
        "{missing}"
    );
    assert_eq!(missing.matches("such fix").count(), 1, "{missing}");
    assert!(
        !fixture.app.join("doge.lock").exists(),
        "--locked never writes"
    );

    stdout(&fixture.doge("cache-a", &["bark"]));
    fixture.depend(false);
    std::fs::write(fixture.app.join("main.doge"), "bark 0\nwow\n").expect("app entry");
    let stale = failure(&fixture.doge("cache-a", &["bark", "--locked"]));
    assert!(
        stale.contains("which the project does not use, and --locked forbids removing it"),
        "{stale}"
    );

    assert_eq!(stdout(&fixture.doge("cache-a", &["bark"])), "0\n");
    assert_eq!(
        fixture.lock(),
        "# doge.lock: generated by doge, do not edit\n",
        "the unused pin is pruned"
    );
}

#[test]
fn update_names_only_declared_git_dependencies() {
    let fixture = Fixture::new("update");
    commit_answer(&fixture.lib, 1);
    let unknown = failure(&fixture.doge("cache-a", &["update", "nope"]));
    assert!(
        unknown.contains("doge.toml declares no dependency named nope"),
        "{unknown}"
    );
}

#[test]
fn a_git_failure_has_one_headline_and_one_fix() {
    let fixture = Fixture::new("failure");
    std::fs::write(
        fixture.app.join("doge.toml"),
        format!(
            "[package]\nname = \"app\"\n\n[dependencies]\nlib = {{ git = \"file://{}/missing\" }}\n",
            fixture.root.display()
        ),
    )
    .expect("app manifest");
    let stderr = failure(&fixture.doge("cache-a", &["check"]));
    assert!(stderr.starts_with("very git. much fail."), "{stderr}");
    assert!(stderr.contains("doge could not clone file://"), "{stderr}");
    assert!(
        stderr.contains("does not appear to be a git repository"),
        "{stderr}"
    );
    assert_eq!(stderr.matches("such fix").count(), 1, "{stderr}");
}

#[test]
fn the_language_server_fetches_a_git_dependency_and_pins_it() {
    let fixture = Fixture::new("lsp");
    let pinned = commit_answer(&fixture.lib, 7);
    let mut command = doge();
    command
        .current_dir(&fixture.app)
        .env("DOGE_CACHE_DIR", fixture.root.join("lsp-cache"));
    let mut session = crate::lsp::Session::start(command);
    let main = fixture.app.join("main.doge");
    let uri = format!("file://{}", main.display());
    session.send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#);
    session.wait_for(|m| m.contains(r#""id":1"#));
    session.send(r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#);
    session.send(&format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{uri}","languageId":"doge","version":1,"text":"so lib\nbark lib.answer()\nwow\n"}}}}}}"#
    ));
    let published = session.wait_for(|m| m.contains("publishDiagnostics"));
    assert!(
        published.contains(r#""diagnostics":[]"#),
        "the fetched dependency resolves, got {published}"
    );
    session.finish();
    assert!(fixture.lock().contains(&pinned), "{}", fixture.lock());
}

/// Commits `source` as the lib package's entry.
fn commit_entry(lib: &Path, source: &str) {
    std::fs::write(lib.join("main.doge"), source).expect("write the lib entry");
    git(lib, &["add", "."]);
    git(lib, &["commit", "--quiet", "-m", "entry"]);
}

/// A git dependency's warnings stay hidden, as cargo caps a non-local
/// dependency's lints; its errors still show, and a path dependency's warnings
/// show as the project's own do.
#[test]
fn warnings_from_a_git_dependency_are_hidden_but_its_errors_are_not() {
    let fixture = Fixture::new("cap-warnings");
    let unused = "such answer:\n    such unused = 1\n    return 1\nwow\nwow\n";
    commit_entry(&fixture.lib, unused);

    let quiet = fixture.doge("cache", &["check", "--deny-warnings"]);
    assert_eq!(quiet.status.code(), Some(0), "{}", failure_text(&quiet));
    assert!(quiet.stderr.is_empty(), "{}", failure_text(&quiet));
    assert_eq!(stdout(&fixture.doge("cache", &["bark"])), "1\n");

    let near = fixture.root.join("near");
    std::fs::create_dir_all(&near).expect("create the path dependency");
    std::fs::write(near.join("doge.toml"), "[package]\nname = \"near\"\n").expect("near manifest");
    std::fs::write(near.join("main.doge"), unused).expect("near entry");
    let manifest = fixture.app.join("doge.toml");
    let declared = std::fs::read_to_string(&manifest).expect("app manifest");
    std::fs::write(
        &manifest,
        format!("{declared}near = {{ path = \"../near\" }}\n"),
    )
    .expect("declare near");
    std::fs::write(
        fixture.app.join("main.doge"),
        "so lib\nso near\nbark lib.answer() + near.answer()\nwow\n",
    )
    .expect("app entry");
    let shown = fixture.doge("cache", &["check"]);
    let stderr = failure_text(&shown);
    assert_eq!(shown.status.code(), Some(0), "{stderr}");
    assert_eq!(stderr.matches("(warning W0302)").count(), 1, "{stderr}");
    assert!(stderr.contains("near"), "{stderr}");

    commit_entry(
        &fixture.lib,
        "such answer:\n    such unused = 1\n    return nope\nwow\nwow\n",
    );
    let _ = fixture.doge("cache", &["update"]);
    let broken = fixture.doge("cache", &["check"]);
    let stderr = failure(&broken);
    assert!(
        stderr.contains("doge does not know the name nope"),
        "{stderr}"
    );
    assert_eq!(stderr.matches("(warning W0302)").count(), 1, "{stderr}");
}

fn failure_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}
