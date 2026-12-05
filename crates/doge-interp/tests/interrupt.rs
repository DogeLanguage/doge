//! The interrupt is process-wide, so its cases run one after another in a
//! single test, in a process of its own where no other test can be stopped by
//! it.

use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use doge_compiler as dc;
use doge_interp::{interrupt, take_interrupt, Interp};
use doge_runtime::{interrupted, pack_fetch, spawn_pup, Packed, Value};

const STOPPED: &str = "stopped by ctrl-c";
/// Long enough for every case to reach the wait it tests.
const PRESSED_AFTER: Duration = Duration::from_millis(500);
const PATIENCE: Duration = Duration::from_secs(1);
/// Set in the child process the standard input cases run in.
const STDIN_CHILD: &str = "DOGE_STDIN_CHILD";
/// What the child prints once every stopped read is under way.
const STOPPED_ALL: &str = "stopped every read";
/// How long the child may take before the test gives up on it.
const CHILD_PATIENCE: Duration = Duration::from_secs(60);

/// Runs `source` with Ctrl-C pressed before it starts, or `PRESSED_AFTER` it
/// starts from another thread. Returns the error message, how long the run
/// went on after the press, and whether the interrupt was still pending for
/// the session to take.
fn run(source: &'static str, pressed_first: bool) -> (String, Duration, bool) {
    on_big_stack(move || {
        let program = dc::load_program("test.doge", source).expect("parses and loads");
        take_interrupt();
        let (pressed, pressed_at) = mpsc::channel();
        let press = move || {
            let _ = pressed.send(Instant::now());
            interrupt();
        };
        if pressed_first {
            press();
        } else {
            thread::spawn(move || {
                thread::sleep(PRESSED_AFTER);
                press();
            });
        }
        let err = Interp::new()
            .run(Arc::new(program))
            .expect_err("the interrupt stops the run");
        let took = pressed_at.recv().expect("pressed").elapsed();
        let pending = take_interrupt();
        assert!(!take_interrupt(), "taking the interrupt clears it");
        (err.message, took, pending)
    })
}

fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    thread::Builder::new()
        .stack_size(doge_runtime::BIG_STACK_BYTES)
        .spawn(f)
        .expect("spawns")
        .join()
        .expect("joins")
}

fn assert_stopped_promptly(case: &str, source: &'static str) {
    let (message, took, pending) = run(source, false);
    assert_eq!(message, STOPPED, "{case}");
    assert!(
        pending,
        "{case}: the interrupt stays pending until the session takes it"
    );
    assert!(took < PATIENCE, "{case}: took {took:?}");
}

#[test]
fn an_interrupt_stops_loops_and_waits_and_cannot_be_caught() {
    let (message, _, pending) = run(
        "such n = 0\npls\n    while true:\n        n += 1\noh no e!\n    n = -1\n\nwow\n",
        true,
    );
    assert_eq!(message, STOPPED);
    assert!(pending);

    assert_stopped_promptly(
        "nap.rest",
        "so nap\npls\n    nap.rest(30)\noh no e!\n    bark e\n\nwow\n",
    );
    assert_stopped_promptly(
        "pack.fetch",
        "so nap\nso pack\n\nsuch sleepy:\n    nap.rest(30)\nwow\n\n\
         such pup = pack.zoom(sleepy, [])\npack.fetch(pup)\nwow\n",
    );
    assert_stopped_promptly(
        "pack.sniff",
        "so nap\nso pack\n\nsuch hold much bowl:\n    nap.rest(30)\nwow\n\n\
         such bowl = pack.bowl()\nsuch pup = pack.zoom(hold, [bowl])\npack.sniff(bowl)\nwow\n",
    );
    assert_stopped_promptly(
        "howl.accept",
        "so howl\nsuch server = howl.listen(\"127.0.0.1\", 0)\nhowl.accept(server)\nwow\n",
    );
    assert_stopped_promptly(
        "howl.recv",
        "so howl\nsuch server = howl.listen(\"127.0.0.1\", 0)\n\
         such client = howl.connect(\"127.0.0.1\", howl.port(server))\n\
         such conn = howl.accept(server)\nhowl.recv(client, 10)\nwow\n",
    );
    assert_stopped_promptly(
        "howl.send",
        "so howl\nsuch server = howl.listen(\"127.0.0.1\", 0)\n\
         such client = howl.connect(\"127.0.0.1\", howl.port(server))\n\
         such conn = howl.accept(server)\nsuch chunk = \"x\" * 1000000\n\
         while true:\n    howl.send(client, chunk)\nwow\n",
    );
    assert_stopped_promptly(
        "howl.get",
        "so howl\nsuch server = howl.listen(\"127.0.0.1\", 0)\nsuch port = howl.port(server)\n\
         howl.get(\"http://127.0.0.1:{port}/\")\nwow\n",
    );
    assert_stopped_promptly(
        "howl.request",
        "so howl\nsuch server = howl.listen(\"127.0.0.1\", 0)\nsuch port = howl.port(server)\n\
         howl.request(\"POST\", \"http://127.0.0.1:{port}/\", {\"body\": \"much\"})\nwow\n",
    );
    #[cfg(unix)]
    assert_stopped_promptly(
        "chase.run",
        "so chase\nchase.run(\"sleep\", [\"30\"], none)\nwow\n",
    );

    let took = on_big_stack(|| {
        let pup = spawn_pup(|| {
            while !interrupted() {
                thread::sleep(Duration::from_millis(1));
            }
            Ok(Packed::None)
        })
        .expect("starts a pup");
        interrupt();
        assert!(take_interrupt());
        let started = Instant::now();
        pack_fetch(&pup).expect("the pup ends");
        started.elapsed()
    });
    assert!(
        took < PATIENCE,
        "a pup keeps the interrupt its parent took: {took:?}"
    );
}

/// Where Ctrl-C is caught, a read of standard input waits on a thread of its
/// own, so an interrupt stops it at once; the read it leaves under way keeps
/// its text for the next one. Standard input belongs to the process, so the
/// cases run in a child whose input stays open until every read has stopped.
#[test]
fn a_read_of_standard_input_stops_promptly() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    if std::env::var_os(STDIN_CHILD).is_some() {
        return stdin_cases();
    }
    let mut child = Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            "a_read_of_standard_input_stops_promptly",
            "--nocapture",
        ])
        .env(STDIN_CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the test binary starts again");
    let mut input = child.stdin.take().expect("piped stdin");
    let output = BufReader::new(child.stdout.take().expect("piped stdout"));
    let (stopped_all, stopped) = mpsc::channel();
    thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            if line == STOPPED_ALL {
                let _ = stopped_all.send(());
            }
        }
    });
    let ready = stopped.recv_timeout(CHILD_PATIENCE);
    let _ = input.write_all(b"much\nmore\nwow");
    drop(input);
    let started = Instant::now();
    while ready.is_ok() && started.elapsed() < CHILD_PATIENCE {
        if child
            .try_wait()
            .expect("the child can be waited on")
            .is_some()
        {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let result = child.wait_with_output().expect("the child ends");
    assert!(
        ready.is_ok() && result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn stdin_cases() {
    doge_runtime::catch_interrupts();
    assert_stopped_promptly("gib", "gib()\nwow\n");
    assert_stopped_promptly("env.slurp", "so env\nenv.slurp()\nwow\n");
    assert_stopped_promptly(
        "a pup's gib",
        "so pack\n\nsuch read:\n    return gib()\nwow\n\n\
         such pup = pack.zoom(read, [])\npack.fetch(pup)\nwow\n",
    );
    println!("{STOPPED_ALL}");
    take_interrupt();
    let line = doge_runtime::gib(None).expect("reads the line the stopped reads waited for");
    assert_eq!(line.to_string(), "much");
    let rest = doge_runtime::env_slurp().expect("reads the rest");
    assert_eq!(rest.to_string(), "more\nwow");
    assert!(matches!(
        doge_runtime::gib(None).expect("reads the end"),
        Value::None
    ));
}
