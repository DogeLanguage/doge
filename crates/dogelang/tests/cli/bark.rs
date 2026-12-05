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

#[cfg(unix)]
#[test]
fn a_non_utf8_argument_reaches_the_script_lossily_on_both_engines() {
    use std::os::unix::ffi::OsStringExt;
    let fixture = cli_fixtures_dir().join("args_echo.doge");
    let arg = std::ffi::OsString::from_vec(vec![b'a', 0xff, b'b']);
    for interp in [false, true] {
        let mut cmd = doge_cached();
        cmd.arg("bark").arg(&fixture).arg("plain").arg(&arg);
        if interp {
            cmd.env("DOGE_INTERP", "1");
        }
        let output = cmd.output().expect("the doge binary should run");
        assert!(
            output.status.success(),
            "interp={interp}, stderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8(output.stdout).expect("utf-8 stdout"),
            "plain\na\u{fffd}b\n",
            "interp={interp}"
        );
    }
}

/// Each shape nested as deep as `doge check` accepts ([`doge_compiler::MAX_NESTING`])
/// builds and runs, and the interpreter agrees.
#[test]
fn the_deepest_nesting_check_accepts_builds_and_runs_on_both_engines() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("deepest-nesting");
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    let shapes = [
        ("list", "bark len(", "[", "1", "]", ")"),
        ("call", "bark ", "f(1, ", "1", ")", ""),
        (
            "comprehension",
            "bark len(",
            "[y for y in ",
            "[1]",
            "]",
            ")",
        ),
    ];
    let header = "such f much a, many r:\n    return a\nwow\n";
    for (name, lead, open, inner, close, tail) in shapes {
        let program = |depth: usize| {
            let (opens, closes) = (open.repeat(depth), close.repeat(depth));
            format!("{header}{lead}{opens}{inner}{closes}{tail}\nwow\n")
        };
        let script = dir.join(format!("{name}.doge"));
        let accepted = |depth: usize| {
            std::fs::write(&script, program(depth)).expect("write the probe");
            let output = doge_cached().arg("check").arg(&script).output();
            output.expect("the doge binary should run").status.success()
        };
        let depth = (1..=doge_compiler::MAX_NESTING)
            .rev()
            .find(|&depth| accepted(depth))
            .unwrap_or_else(|| panic!("no {name} depth passes check"));
        assert!(
            depth + 5 >= doge_compiler::MAX_NESTING,
            "{name}: only {depth} deep"
        );
        std::fs::write(&script, program(depth)).expect("write the probe");
        for interp in [false, true] {
            let mut command = doge_cached();
            if interp {
                command.env("DOGE_INTERP", "1");
            }
            let output = command
                .arg("bark")
                .arg(&script)
                .output()
                .expect("doge should run");
            assert_eq!(
                (
                    String::from_utf8_lossy(&output.stdout),
                    output.status.success()
                ),
                ("1\n".into(), true),
                "{name} at depth {depth}, interp={interp}, stderr:\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}

/// 990 calls deep, each frame evaluating a 120-deep expression: within the
/// recursion limit, but past an 8 MiB native stack in a release build.
#[test]
fn compiled_code_runs_on_a_stack_as_big_as_the_interpreters() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("big-stack");
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    let nested = format!("{}down(k - 1){}", "(0 + ".repeat(120), ")".repeat(120));
    let script = dir.join("deep_frames.doge");
    std::fs::write(
        &script,
        format!(
            "such down much k:\n    if k == 0:\n        return 0\n    return 1 + {nested}\nwow\nbark down(990)\nwow\n"
        ),
    )
    .expect("write the probe");
    let output = doge_cached()
        .arg("bark")
        .arg(&script)
        .output()
        .expect("the doge binary should run");
    assert!(
        output.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "990\n");
}

/// The script's pid is found as the child of `doge`, then signalled from outside.
/// SIGABRT stands for a crash: Rust's own SIGSEGV handler resumes a process that
/// was only sent the signal.
#[cfg(target_os = "linux")]
#[test]
fn a_script_killed_by_a_signal_exits_with_128_plus_the_signal() {
    use std::process::Stdio;

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("signalled");
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    let script = dir.join("waits.doge");
    std::fs::write(&script, "such line = gib()\nbark \"much signalled\"\nwow\n")
        .expect("write the script");
    for (signal, number, color) in [
        ("TERM", 15, "never"),
        ("TERM", 15, "always"),
        ("ABRT", 6, "never"),
    ] {
        let doge = doge_cached()
            .args(["--color", color, "bark"])
            .arg(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the doge binary should start");
        let child = child_of(doge.id());
        let killed = std::process::Command::new("kill")
            .arg(format!("-{signal}"))
            .arg(child.to_string())
            .status()
            .expect("kill should run");
        assert!(killed.success());
        let output = doge.wait_with_output().expect("doge should finish");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(128 + number), "{stderr}");
        if number == 15 {
            let headline = match color {
                "always" => "\x1b[1;31mvery stop. much signal.\x1b[0m",
                _ => "very stop. much signal.",
            };
            assert_eq!(
                stderr,
                format!("{headline}\n\n  your script was stopped by signal 15 (SIGTERM).\n")
            );
        } else {
            assert!(stderr.starts_with("very bug. much sorry."), "{stderr}");
            assert!(stderr.contains("signal 6 (SIGABRT)"), "{stderr}");
        }
    }
}

/// Waits (through a possible first build) for `parent`'s child process, which
/// any of its threads may have spawned.
#[cfg(target_os = "linux")]
fn child_of(parent: u32) -> u32 {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
    while std::time::Instant::now() < deadline {
        let children: String = std::fs::read_dir(format!("/proc/{parent}/task"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|task| std::fs::read_to_string(task.path().join("children")).ok())
            .collect::<Vec<_>>()
            .join(" ");
        let script = children
            .split_whitespace()
            .filter_map(|pid| pid.parse::<u32>().ok())
            .find(|pid| {
                std::fs::read_to_string(format!("/proc/{pid}/comm"))
                    .is_ok_and(|comm| comm.starts_with("doge_script_"))
            });
        if let Some(pid) = script {
            return pid;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("doge never started the script");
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

/// Output to a pipe is block-buffered, but everything printed before a wait is
/// written out first, so a script stopped by a signal while waiting keeps it.
#[cfg(target_os = "linux")]
#[test]
fn lines_printed_before_a_wait_survive_a_signal() {
    use std::io::Read;
    use std::process::Stdio;

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("flushed");
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    let script = dir.join("rests.doge");
    std::fs::write(
        &script,
        "so nap\nfor i in range(5):\n    bark \"line {i}\"\nnap.rest(30)\nwow\n",
    )
    .expect("write the script");
    let expected = "line 0\nline 1\nline 2\nline 3\nline 4\n";
    for interpreted in [false, true] {
        let mut cmd = doge_cached();
        cmd.arg("bark")
            .arg(&script)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if interpreted {
            cmd.env("DOGE_INTERP", "1");
        }
        let mut doge = cmd.spawn().expect("the doge binary should start");
        let mut stdout = doge.stdout.take().expect("piped stdout");
        let (sender, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut seen = vec![0u8; expected.len()];
            let _ = sender.send(stdout.read_exact(&mut seen).map(|()| seen));
        });
        let seen = lines.recv_timeout(std::time::Duration::from_secs(600));
        assert!(
            doge.try_wait().is_ok_and(|status| status.is_none()),
            "the lines should arrive while the script waits (interpreted: {interpreted})"
        );
        let target = if interpreted {
            doge.id()
        } else {
            child_of(doge.id())
        };
        let killed = std::process::Command::new("kill")
            .arg("-TERM")
            .arg(target.to_string())
            .status()
            .expect("kill should run");
        assert!(killed.success());
        let _ = doge.wait();
        let seen = seen.expect("the lines should arrive");
        assert_eq!(
            String::from_utf8_lossy(&seen.expect("stdout should stay open")),
            expected,
            "interpreted: {interpreted}"
        );
    }
}
