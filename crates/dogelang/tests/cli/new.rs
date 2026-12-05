use std::path::PathBuf;

use crate::common::{doge, doge_cached};

#[test]
fn new_scaffolds_a_project_that_runs() {
    let workdir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/new-project"));
    let _ = std::fs::remove_dir_all(&workdir);
    std::fs::create_dir_all(&workdir).expect("scratch dir");

    let created = doge()
        .arg("new")
        .arg("demo")
        .current_dir(&workdir)
        .output()
        .expect("the doge binary should run");
    assert!(created.status.success(), "doge new should exit 0");
    let project = workdir.join("demo");
    assert!(project.join("doge.toml").is_file(), "a manifest is written");
    assert!(project.join("main.doge").is_file(), "an entry is written");
    let ignore = std::fs::read_to_string(project.join(".gitignore")).expect(".gitignore");
    assert!(ignore.contains("/demo\n/demo.exe\n"), "{ignore}");
    assert!(project.join("README.md").is_file(), "a README is written");

    let tested = doge()
        .arg("test")
        .current_dir(&project)
        .output()
        .expect("the doge binary should run");
    assert!(
        tested.status.success(),
        "the sample test passes:\n{}",
        String::from_utf8_lossy(&tested.stdout)
    );
    let formatted = doge()
        .args(["fmt", "--check"])
        .current_dir(&project)
        .output()
        .expect("the doge binary should run");
    assert!(
        formatted.status.success(),
        "the scaffold is formatted:\n{}",
        String::from_utf8_lossy(&formatted.stderr)
    );

    let run = doge_cached()
        .arg("bark")
        .current_dir(&project)
        .output()
        .expect("the doge binary should run");
    assert!(
        run.status.success(),
        "the scaffolded project should run, stderr:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stdout = String::from_utf8(run.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("much hello from demo"),
        "the scaffold greets, got:\n{stdout}"
    );
}

#[test]
fn new_refuses_to_overwrite_an_existing_directory() {
    let workdir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/new-existing"));
    let _ = std::fs::remove_dir_all(&workdir);
    std::fs::create_dir_all(workdir.join("taken")).expect("scratch dir");

    let output = doge()
        .arg("new")
        .arg("taken")
        .current_dir(&workdir)
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(1), "an occupied name exits 1");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("very exists. much occupied."),
        "should be doge-flavored, got:\n{stderr}"
    );
}

#[test]
fn new_rejects_a_path_traversal_name() {
    let workdir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/new-traversal"));
    let _ = std::fs::remove_dir_all(&workdir);
    std::fs::create_dir_all(&workdir).expect("scratch dir");

    let output = doge()
        .arg("new")
        .arg("../escaped")
        .current_dir(&workdir)
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(1), "an invalid name exits 1");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("very name. much invalid."),
        "should be doge-flavored, got:\n{stderr}"
    );
    assert!(
        !workdir.parent().unwrap().join("escaped").exists(),
        "nothing may be created outside the working directory"
    );
}

fn scratch(name: &str) -> PathBuf {
    let workdir = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/new-cases")).join(name);
    let _ = std::fs::remove_dir_all(&workdir);
    std::fs::create_dir_all(&workdir).expect("scratch dir");
    workdir
}

#[test]
fn new_refuses_names_that_are_not_package_names_with_a_valid_one_to_use() {
    let workdir = scratch("invalid");
    for (name, suggestion) in [("9lives", "doge new lives"), ("-x", "doge new x")] {
        let output = doge()
            .args(["new", "--", name])
            .current_dir(&workdir)
            .output()
            .expect("the doge binary should run");
        assert_eq!(output.status.code(), Some(1), "{name}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("very name. much invalid."), "{stderr}");
        assert!(stderr.contains(suggestion), "{stderr}");
    }
    assert_eq!(std::fs::read_dir(&workdir).expect("list").count(), 0);
}

fn git_available() -> bool {
    std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

#[test]
fn new_starts_a_git_repository_only_outside_one() {
    if !git_available() {
        return;
    }
    let workdir = scratch("git");
    // Git stops looking for an enclosing repository at the ceiling's children.
    let ceiling = workdir.parent().expect("a parent").to_path_buf();
    let created = doge()
        .args(["new", "fresh"])
        .current_dir(&workdir)
        .env("GIT_CEILING_DIRECTORIES", &ceiling)
        .output()
        .expect("the doge binary should run");
    assert!(created.status.success());
    assert!(
        workdir.join("fresh/.git").is_dir(),
        "a repository is started"
    );

    let nested = doge()
        .args(["new", "nested"])
        .current_dir(workdir.join("fresh"))
        .env("GIT_CEILING_DIRECTORIES", &ceiling)
        .output()
        .expect("the doge binary should run");
    assert!(nested.status.success());
    assert!(
        !workdir.join("fresh/nested/.git").exists(),
        "inside a repository, no second one is started"
    );
}

#[test]
fn init_makes_an_existing_directory_a_project_without_overwriting() {
    let workdir = scratch("init");
    let dir = workdir.join("my-tool");
    std::fs::create_dir_all(&dir).expect("project dir");
    std::fs::write(dir.join("README.md"), "mine\n").expect("seed README");
    std::fs::write(dir.join(".gitignore"), "/notes").expect("seed .gitignore");

    let output = doge()
        .arg("init")
        .current_dir(&dir)
        .output()
        .expect("the doge binary should run");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).ends_with(", now doge bark\n"));
    let manifest = std::fs::read_to_string(dir.join("doge.toml")).expect("manifest");
    assert!(manifest.contains("name = \"my-tool\""), "{manifest}");
    assert_eq!(
        std::fs::read_to_string(dir.join("README.md")).expect("README"),
        "mine\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join(".gitignore")).expect(".gitignore"),
        "/notes\n/my-tool\n/my-tool.exe\n"
    );
    assert!(dir.join("test_greeting.doge").is_file());

    let again = doge()
        .arg("init")
        .current_dir(&dir)
        .output()
        .expect("the doge binary should run");
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).starts_with("very project. much exists."));

    let odd = workdir.join("9odd");
    std::fs::create_dir_all(&odd).expect("odd dir");
    let refused = doge()
        .arg("init")
        .arg(&odd)
        .output()
        .expect("the doge binary should run");
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("doge init --name odd"));
    let named = doge()
        .args(["init", "--name", "odd", "9odd"])
        .current_dir(&workdir)
        .output()
        .expect("the doge binary should run");
    assert!(named.status.success());
    assert_eq!(
        String::from_utf8_lossy(&named.stdout),
        "such init: 9odd is now the project odd, now cd 9odd && doge bark\n"
    );
}

#[test]
fn init_keeps_existing_code_and_writes_no_sample_beside_it() {
    let dir = scratch("init-code");
    std::fs::write(dir.join("main.doge"), "bark 1\nwow\n").expect("seed main");
    let output = doge()
        .args(["init", "--name", "app"])
        .arg(&dir)
        .output()
        .expect("the doge binary should run");
    assert!(output.status.success());
    assert_eq!(
        std::fs::read_to_string(dir.join("main.doge")).expect("main"),
        "bark 1\nwow\n"
    );
    assert!(!dir.join("greeting.doge").exists());
}
