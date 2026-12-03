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

    let scripts = cache_dir().join("scripts");
    assert!(
        scripts.exists() && scripts.read_dir().expect("scripts dir").next().is_some(),
        "a cache entry should have been written under {}",
        scripts.display()
    );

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
    // Without the build lock, one process's cargo relink races another's run of
    // the shared cache entry ("os error 2").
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

/// `doge bark x.doge | head -1`: once the reader is gone the program stops
/// quietly with status 141, on both engines, never a crash report.
#[cfg(unix)]
#[test]
fn a_reader_that_closes_early_ends_the_program_quietly() {
    use std::io::Read;
    use std::process::Stdio;

    let script = cli_fixtures_dir().join("endless_bark.doge");
    for interpreted in [false, true] {
        let mut cmd = doge_cached();
        cmd.arg("bark")
            .arg(&script)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if interpreted {
            cmd.env("DOGE_INTERP", "1");
        }
        let mut child = cmd.spawn().expect("the doge binary should run");
        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut first = [0u8; 8];
        stdout.read_exact(&mut first).expect("some output first");
        assert_eq!(&first, b"much wow");
        drop(stdout);
        let output = child.wait_with_output().expect("doge should finish");
        assert_eq!(
            output.status.code(),
            Some(141),
            "interpreted: {interpreted}"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "",
            "interpreted: {interpreted}"
        );
    }
}
