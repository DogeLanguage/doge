use crate::common::{cache_dir, cli_fixtures_dir, doge_cached, examples_dir};

#[test]
fn bark_runs_and_caches() {
    let hello = examples_dir().join("hello.doge");
    let expected = std::fs::read_to_string(examples_dir().join("hello.out")).expect("hello.out");

    let first = doge_cached()
        .arg("bark")
        .arg(&hello)
        .output()
        .expect("the doge binary should run");
    assert!(first.status.success(), "first run should exit 0");
    assert_eq!(String::from_utf8_lossy(&first.stdout), expected);

    // After the first build, the script's cache entry must exist on disk.
    let scripts = cache_dir().join("scripts");
    assert!(
        scripts.exists() && scripts.read_dir().expect("scripts dir").next().is_some(),
        "a cache entry should have been written under {}",
        scripts.display()
    );

    // The second run is a cache hit and must produce identical output.
    let second = doge_cached()
        .arg("bark")
        .arg(&hello)
        .output()
        .expect("the doge binary should run");
    assert!(second.status.success(), "second run should exit 0");
    assert_eq!(String::from_utf8_lossy(&second.stdout), expected);
}

#[test]
fn bark_prints_a_function_value() {
    // func_value.doge uses a bare function name as a value — now a first-class
    // function that `bark` prints as `<function name>`.
    let fixture = cli_fixtures_dir().join("func_value.doge");
    let output = doge_cached()
        .arg("bark")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert!(output.status.success(), "a function value runs cleanly");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert_eq!(stdout, "<function shout>\n");
}

#[test]
fn bark_prints_a_class_value_and_it_constructs() {
    // class_value.doge uses a bare class name as a value — a callable that `bark`
    // prints as `<class Name>` and that builds an instance when called.
    let fixture = cli_fixtures_dir().join("class_value.doge");
    let output = doge_cached()
        .arg("bark")
        .arg(&fixture)
        .output()
        .expect("the doge binary should run");

    assert!(output.status.success(), "a class value runs cleanly");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert_eq!(stdout, "<class Shibe>\nbork\n");
}

#[test]
fn bark_forwards_command_line_arguments_to_the_script() {
    // Everything after the script path reaches the program through `env.args()`.
    let fixture = cli_fixtures_dir().join("args_echo.doge");
    let output = doge_cached()
        .arg("bark")
        .arg(&fixture)
        .arg("alpha")
        .arg("beta")
        .output()
        .expect("the doge binary should run");

    assert!(
        output.status.success(),
        "a script reading args runs cleanly, stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert_eq!(stdout, "alpha\nbeta\n", "env.args() should echo both args");
}

#[test]
fn gib_reads_a_line_of_input_and_none_at_end() {
    use std::io::Write;
    use std::process::Stdio;

    // Two lines then EOF: the first two gib calls read them, the third is `none`.
    let fixture = cli_fixtures_dir().join("gib_echo.doge");
    let mut child = doge_cached()
        .arg("bark")
        .arg(&fixture)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the doge binary should start");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"kabosu\ndoge\n")
        .expect("write the input");
    let output = child.wait_with_output().expect("the script should finish");

    assert!(
        output.status.success(),
        "a script reading input runs cleanly, stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    // The prompt prints inline before the first bark; EOF yields `none`.
    assert_eq!(stdout, "name? much hello kabosu\ndoge\nnone\n");
}

#[test]
fn concurrent_builds_of_one_script_all_succeed() {
    // Several `doge` processes building the same script share one cache entry.
    // Without the build lock, one process's cargo relink races another's run
    // ("os error 2"); with it, one builds and the rest reuse the binary.
    let fixture = cli_fixtures_dir().join("concurrent.doge");
    let expected = "much concurrent. very safe.\n";

    let racers: Vec<_> = (0..4)
        .map(|_| {
            let fixture = fixture.clone();
            std::thread::spawn(move || {
                doge_cached()
                    .arg("bark")
                    .arg(&fixture)
                    .output()
                    .expect("the doge binary should run")
            })
        })
        .collect();

    for racer in racers {
        let output = racer.join().expect("a build thread should not panic");
        assert!(
            output.status.success(),
            "every concurrent build should exit 0, stderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    }
}
