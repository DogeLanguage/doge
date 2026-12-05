use std::path::PathBuf;

use crate::common::{doge, native};

/// A scratch file under the target tmp dir, seeded with `content`. `doge fmt`
/// rewrites in place, so tests must point it at throwaway files, never at a
/// checked-in fixture.
fn scratch_file(name: &str, content: &str) -> PathBuf {
    let path = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/fmt")).join(name);
    std::fs::create_dir_all(path.parent().expect("scratch parent")).expect("mkdir scratch");
    std::fs::write(&path, content).expect("seed scratch file");
    path
}

const UNFORMATTED: &str = "such xs=[1,2 , 3]\nbark  xs[ 0 ]\nwow\n";
const FORMATTED: &str = "such xs = [1, 2, 3]\nbark xs[0]\nwow\n";

#[test]
fn fmt_rewrites_a_file_in_place() {
    let path = scratch_file("rewrite.doge", UNFORMATTED);
    let output = doge()
        .arg("fmt")
        .arg(&path)
        .output()
        .expect("doge should run");
    assert!(output.status.success(), "fmt should exit 0");
    assert_eq!(
        std::fs::read_to_string(&path).expect("read back"),
        FORMATTED
    );
}

#[test]
fn fmt_check_fails_on_unformatted_and_leaves_the_file() {
    let path = scratch_file("check_bad.doge", UNFORMATTED);
    let output = doge()
        .arg("fmt")
        .arg("--check")
        .arg(&path)
        .output()
        .expect("doge should run");
    assert_eq!(output.status.code(), Some(1), "expected exit 1");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("very"), "doge-flavored, got:\n{stderr}");
    assert_eq!(
        std::fs::read_to_string(&path).expect("read back"),
        UNFORMATTED,
        "--check must not write"
    );
}

#[test]
fn fmt_check_passes_on_a_formatted_file() {
    let path = scratch_file("check_good.doge", FORMATTED);
    let output = doge()
        .arg("fmt")
        .arg("--check")
        .arg(&path)
        .output()
        .expect("doge should run");
    assert!(output.status.success(), "already-formatted should exit 0");
}

#[test]
fn fmt_on_unparseable_source_reports_a_diagnostic() {
    let path = scratch_file("broken.doge", "such =\nwow\n");
    let output = doge()
        .arg("fmt")
        .arg(&path)
        .output()
        .expect("doge should run");
    assert_eq!(output.status.code(), Some(1), "expected exit 1");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("very"),
        "doge-flavored diagnostic, got:\n{stderr}"
    );
}

/// A scratch directory holding `files`.
fn scratch_dir(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/fmt-dirs")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    for (file, contents) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("scratch dirs");
        std::fs::write(path, contents).expect("seed a file");
    }
    dir
}

fn fmt_in(dir: &PathBuf, args: &[&str]) -> std::process::Output {
    doge()
        .arg("fmt")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("doge should run")
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).expect("read back")
}

#[test]
fn fmt_formats_directories_and_defaults_to_the_project() {
    let dir = scratch_dir(
        "project",
        &[
            ("doge.toml", "[package]\nname = \"app\"\n"),
            ("main.doge", UNFORMATTED),
            ("lib/util.doge", UNFORMATTED),
            ("lib/done.doge", FORMATTED),
            (".hidden/x.doge", UNFORMATTED),
            ("target/x.doge", UNFORMATTED),
            ("notes.txt", UNFORMATTED),
        ],
    );
    let output = fmt_in(&dir.join("lib"), &[]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("such format: lib/util.doge") || stdout.contains("util.doge"),
        "{stdout}"
    );
    assert!(
        !stdout.contains("done.doge"),
        "an unchanged file is not rewritten: {stdout}"
    );
    assert_eq!(read(dir.join("main.doge")), FORMATTED);
    assert_eq!(read(dir.join("lib/util.doge")), FORMATTED);
    assert_eq!(read(dir.join(".hidden/x.doge")), UNFORMATTED);
    assert_eq!(read(dir.join("target/x.doge")), UNFORMATTED);
    assert_eq!(read(dir.join("notes.txt")), UNFORMATTED);
}

#[test]
fn fmt_check_lists_every_file_and_diff_prints_a_unified_diff() {
    let dir = scratch_dir(
        "check",
        &[
            ("a.doge", UNFORMATTED),
            ("b/c.doge", UNFORMATTED),
            ("ok.doge", FORMATTED),
        ],
    );
    let output = fmt_in(&dir, &["--check", "a.doge", "b", "ok.doge"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!(
            "2 files need formatting:\n    a.doge\n    {}\n",
            native("b/c.doge")
        )),
        "{stderr}"
    );

    let output = fmt_in(&dir, &["--diff", "a.doge"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "--- a.doge\n+++ a.doge\n@@ -1,3 +1,3 @@\n-such xs=[1,2 , 3]\n-bark  xs[ 0 ]\n+such xs = [1, 2, 3]\n+bark xs[0]\n wow\n"
    );
    assert_eq!(read(dir.join("a.doge")), UNFORMATTED, "--diff never writes");
}

#[test]
fn fmt_dash_formats_stdin_to_stdout() {
    use std::io::Write;
    let mut child = doge()
        .args(["fmt", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("doge should start");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(UNFORMATTED.as_bytes())
        .expect("write source");
    let output = child.wait_with_output().expect("doge should finish");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), FORMATTED);
}

#[cfg(unix)]
#[test]
fn fmt_keeps_permissions_and_symlinks_and_leaves_no_temporary_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch_dir("atomic", &[("real/x.doge", UNFORMATTED)]);
    let real = dir.join("real/x.doge");
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o750)).expect("chmod");
    std::os::unix::fs::symlink(&real, dir.join("link.doge")).expect("link");
    let output = fmt_in(&dir, &["link.doge"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(read(real.clone()), FORMATTED);
    let link = std::fs::symlink_metadata(dir.join("link.doge")).expect("stat link");
    assert!(link.file_type().is_symlink(), "the link stays a link");
    let mode = std::fs::metadata(&real).expect("stat").permissions().mode();
    assert_eq!(mode & 0o777, 0o750);
    let entries = std::fs::read_dir(dir.join("real")).expect("list").count();
    assert_eq!(entries, 1, "no temporary file is left behind");
}

#[test]
fn fmt_reports_a_bad_file_and_still_formats_the_rest() {
    let dir = scratch_dir(
        "mixed",
        &[("bad.doge", "such =\nwow\n"), ("good.doge", UNFORMATTED)],
    );
    let output = fmt_in(&dir, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(read(dir.join("good.doge")), FORMATTED);
    let output = fmt_in(&dir, &["missing.doge"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("very missing. much file."));
}

#[test]
fn fmt_warns_about_a_directory_with_no_doge_files() {
    let dir = scratch_dir(
        "empty",
        &[
            ("notes/readme.txt", "no doge here"),
            ("ok.doge", "bark 1\nwow\n"),
        ],
    );
    let output = fmt_in(&dir, &["notes", "ok.doge"]);
    assert_eq!(output.status.code(), Some(0), "a warning never fails");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert_eq!(
        stderr,
        "very folder. much empty. (warning)\n\n  doge found no .doge files in notes\n\n\
         such fix: check the path; hidden directories and target/ are skipped\n"
    );
}

#[cfg(unix)]
#[test]
fn fmt_refuses_a_read_only_file_and_keeps_crlf_endings() {
    use std::os::unix::fs::PermissionsExt;
    let crlf = "bark  1\r\nwow\r\n";
    let dir = scratch_dir("locked", &[("ro.doge", UNFORMATTED), ("crlf.doge", crlf)]);
    let ro = dir.join("ro.doge");
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o444)).expect("chmod");
    let output = fmt_in(&dir, &[]);
    assert_eq!(read(dir.join("crlf.doge")), "bark 1\r\nwow\r\n");
    if std::fs::OpenOptions::new().write(true).open(&ro).is_ok() {
        return;
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert_eq!(read(ro), UNFORMATTED);
    assert!(
        stderr.starts_with(
            "very file. much locked.\n\n  doge could not write ro.doge: Permission denied"
        ),
        "{stderr}"
    );
}
