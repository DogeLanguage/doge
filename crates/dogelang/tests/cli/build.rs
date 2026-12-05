use std::path::PathBuf;
use std::process::Command;

use crate::common::{cache_dir, cli_fixtures_dir, doge_cached};

#[test]
fn build_produces_standalone_binary() {
    // Its own fixture, not hello.doge: the cache is keyed by source, and another
    // test builds hello.doge concurrently, which would race two builds on the same
    // cached binary.
    let script = cli_fixtures_dir()
        .join("standalone.doge")
        .canonicalize()
        .expect("standalone.doge should exist");
    let expected = "much standalone. very wow.\n";
    let workdir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));

    let build = doge_cached()
        .arg("build")
        .arg(&script)
        .current_dir(&workdir)
        .output()
        .expect("the doge binary should run");
    assert!(
        build.status.success(),
        "build should exit 0, stderr:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let dropped = workdir.join(format!("standalone{}", std::env::consts::EXE_SUFFIX));
    assert!(
        dropped.exists(),
        "build should drop ./standalone in the work dir"
    );

    let run = Command::new(&dropped)
        .output()
        .expect("the built binary should run");
    assert!(run.status.success(), "the standalone binary should exit 0");
    assert_eq!(String::from_utf8_lossy(&run.stdout), expected);
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    dir
}

#[test]
fn build_writes_where_dash_o_says() {
    let script = cli_fixtures_dir()
        .join("standalone.doge")
        .canonicalize()
        .expect("standalone.doge should exist");
    let dir = scratch("build-output");
    let named = dir.join(format!("renamed-bin{}", std::env::consts::EXE_SUFFIX));
    let into_dir = dir.join("bin");
    std::fs::create_dir_all(&into_dir).expect("create the output dir");

    for (dest, expected) in [
        (&named, named.clone()),
        (
            &into_dir,
            into_dir.join(format!("standalone{}", std::env::consts::EXE_SUFFIX)),
        ),
    ] {
        let build = doge_cached()
            .arg("build")
            .arg(&script)
            .arg("-o")
            .arg(dest)
            .current_dir(&dir)
            .output()
            .expect("the doge binary should run");
        assert!(
            build.status.success(),
            "stderr:\n{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&build.stdout),
            format!("such binary: {}\n", expected.display())
        );
        let run = Command::new(&expected).output().expect("the binary runs");
        assert_eq!(
            String::from_utf8_lossy(&run.stdout),
            "much standalone. very wow.\n"
        );
    }
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .expect("read the output dir")
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "no temporary file is left behind");
}

/// Replacing a binary that is still running works: it is renamed over, not
/// rewritten in place (which Linux refuses with "text file busy").
#[cfg(unix)]
#[test]
fn build_replaces_a_running_binary() {
    use std::io::Write;
    use std::process::Stdio;

    let script = cli_fixtures_dir().join("gib_echo.doge");
    let dir = scratch("build-running");
    let dest = dir.join("echo");
    let build = || {
        doge_cached()
            .arg("build")
            .arg("-o")
            .arg(&dest)
            .arg(&script)
            .output()
            .expect("the doge binary should run")
    };
    assert!(build().status.success());
    let mut running = Command::new(&dest)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("the built binary starts");
    let again = build();
    assert!(
        again.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&again.stderr)
    );
    running
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"a\nb\n")
        .expect("feed the running binary");
    assert!(running.wait().expect("it finishes").success());
}

#[test]
fn a_missing_or_unknown_target_is_a_setup_error() {
    let script = cli_fixtures_dir().join("standalone.doge");
    let dir = scratch("build-target");
    for (triple, headline, fix) in [
        (
            "riscv64gc-unknown-none-elf",
            "very target. much missing.",
            "such fix: install it with rustup target add riscv64gc-unknown-none-elf",
        ),
        (
            "doge-unknown-nowhere",
            "very target. much unknown.",
            "such fix: pick one from rustc --print target-list",
        ),
    ] {
        let output = doge_cached()
            .arg("build")
            .arg("--target")
            .arg(triple)
            .arg(&script)
            .current_dir(&dir)
            .output()
            .expect("the doge binary should run");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(stderr.starts_with(headline), "{stderr}");
        assert!(stderr.trim_end().ends_with(fix), "{stderr}");
    }
}

#[test]
fn a_manifest_name_cannot_send_the_binary_outside_the_directory() {
    let dir = scratch("build-escape");
    let project = dir.join("app");
    std::fs::create_dir_all(&project).expect("create the project");
    std::fs::write(
        project.join("doge.toml"),
        "[package]\nname = \"../escaped\"\n",
    )
    .expect("write the manifest");
    std::fs::write(project.join("main.doge"), "bark 1\nwow\n").expect("write the entry");
    let output = doge_cached()
        .arg("build")
        .current_dir(&project)
        .output()
        .expect("the doge binary should run");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.starts_with("very manifest. much confuse."),
        "{stderr}"
    );
    assert!(!dir.join("escaped").exists());
}

#[test]
fn a_project_needing_a_newer_doge_says_so() {
    let project = scratch("build-too-old");
    std::fs::write(
        project.join("doge.toml"),
        "[package]\nname = \"app\"\ndoge = \">=99\"\n",
    )
    .expect("write the manifest");
    std::fs::write(project.join("main.doge"), "bark 1\nwow\n").expect("write the entry");
    let output = doge_cached()
        .arg("check")
        .current_dir(&project)
        .output()
        .expect("the doge binary should run");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.starts_with("very doge. much old."), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "this project needs doge >=99, but this is doge {}",
            env!("CARGO_PKG_VERSION")
        )),
        "{stderr}"
    );
}

/// A built binary carries the source lines its error reports show and nothing
/// else of the build: no comment, and no directory of the machine (the home
/// directory, the checkout, the cache, the project) in the script's path or in
/// any path rustc embeds.
#[test]
fn a_built_binary_carries_no_comment_and_no_build_directory() {
    let dir = scratch("build-no-paths");
    let project = dir.join("kennel");
    std::fs::create_dir_all(project.join("src")).expect("create the project");
    std::fs::write(
        project.join("doge.toml"),
        "[package]\nname = \"kennel\"\nentry = \"src/main.doge\"\n",
    )
    .expect("write the manifest");
    let entry = project.join("src").join("main.doge");
    std::fs::write(
        &entry,
        "# a note only the author sees: hidden-bone-1\nsuch n = 0  # hidden-bone-2\nbark(1 / n)\nwow\n",
    )
    .expect("write the entry");
    let binary = dir.join(format!("built{}", std::env::consts::EXE_SUFFIX));
    let build = doge_cached()
        .arg("build")
        .arg(&entry)
        .arg("-o")
        .arg(&binary)
        .current_dir(&dir)
        .output()
        .expect("the doge binary should run");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let bytes = std::fs::read(&binary).expect("read the built binary");
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut private = vec!["hidden-bone".to_string()];
    for path in [&workspace, &cache_dir(), &dir] {
        private.push(path.to_string_lossy().into_owned());
    }
    for var in ["HOME", "USERPROFILE", "CARGO_HOME"] {
        private.extend(std::env::var(var).ok().filter(|home| home.len() > 1));
    }
    for needle in &private {
        assert!(
            !bytes
                .windows(needle.len())
                .any(|bytes| bytes == needle.as_bytes()),
            "the binary contains {needle:?}"
        );
    }

    let run = Command::new(&binary)
        .output()
        .expect("the built binary should run");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("  src/main.doge:3:"), "{stderr}");
    assert!(stderr.contains("  3 | bark(1 / n)\n"), "{stderr}");
}

#[test]
fn build_refuses_to_write_the_binary_over_a_file_of_the_program() {
    let dir = scratch("build-over-input");
    let script = "bark \"hi\"\nwow\n";
    std::fs::write(dir.join("s.doge"), script).expect("write s.doge");
    std::fs::write(dir.join("hi"), script).expect("write hi");
    std::fs::write(dir.join("main.doge"), "so helper\nbark helper.two()\nwow\n")
        .expect("write main.doge");
    let helper = "such two:\n    return 2\nwow\nwow\n";
    std::fs::write(dir.join("helper.doge"), helper).expect("write helper.doge");
    let refuse = |args: &[&str], file: &str, fix: &str| {
        let output = doge_cached()
            .arg("build")
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("the doge binary should run");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert!(
            stderr.contains(&format!(
                "the binary would replace {file}, which the program is read from"
            )),
            "{stderr}"
        );
        assert!(stderr.contains(fix), "{stderr}");
        assert!(output.stdout.is_empty());
    };
    refuse(
        &["-o", "s.doge", "s.doge"],
        "s.doge",
        "such fix: name another output with -o",
    );
    refuse(
        &["-o", "./helper.doge", "main.doge"],
        "./helper.doge",
        "such fix: name another output with -o",
    );
    if std::env::consts::EXE_SUFFIX.is_empty() {
        refuse(
            &["hi"],
            "./hi",
            "such fix: rename the script to hi.doge, or name another output with -o",
        );
        assert_eq!(std::fs::read_to_string(dir.join("hi")).expect("hi"), script);
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("s.doge")).expect("s"),
        script
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("helper.doge")).expect("helper"),
        helper
    );
}

#[test]
fn a_script_read_from_stdin_builds_doge_program() {
    use std::io::Write;
    use std::process::Stdio;

    let dir = scratch("build-stdin");
    let mut child = doge_cached()
        .args(["build", "-"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the doge binary should run");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"bark \"from stdin\"\nwow\n")
        .expect("feed the script");
    let output = child.wait_with_output().expect("doge build finishes");
    let name = format!("doge_program{}", std::env::consts::EXE_SUFFIX);
    assert!(
        output.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "such binary: {}\n",
            std::path::Path::new(".").join(&name).display()
        )
    );
    let run = Command::new(dir.join(&name))
        .output()
        .expect("the binary runs");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "from stdin\n");
}

#[test]
fn an_unwritable_destination_names_the_cause_and_the_fix() {
    let script = cli_fixtures_dir().join("standalone.doge");
    let dir = scratch("build-unwritable");
    let output = doge_cached()
        .arg("build")
        .arg("-o")
        .arg(dir.join("missing").join("x"))
        .arg(&script)
        .output()
        .expect("the doge binary should run");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.starts_with("very folder. much missing."), "{stderr}");
    assert!(
        stderr
            .trim_end()
            .ends_with("such fix: create the missing directory first, or pick another path"),
        "{stderr}"
    );
    assert!(!stderr.contains("os error"), "{stderr}");
}
