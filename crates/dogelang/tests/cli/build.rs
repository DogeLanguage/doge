use std::path::PathBuf;
use std::process::Command;

use crate::common::{cli_fixtures_dir, doge_cached};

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
