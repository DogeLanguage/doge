use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use crate::common::doge;

/// A `doge repl` fed `input` on a pipe, in `dir`.
fn repl_in(dir: &Path, input: impl AsRef<[u8]>) -> Output {
    let mut child = doge()
        .arg("repl")
        .current_dir(dir)
        .env("DOGE_HISTORY", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the doge binary should start");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(input.as_ref())
        .expect("write the session");
    child.wait_with_output().expect("the repl should finish")
}

/// `(stdout, stderr, exit code)` of a `doge repl` fed `input`.
fn repl(input: &str) -> (String, String, Option<i32>) {
    let output = repl_in(Path::new(env!("CARGO_TARGET_TMPDIR")), input);
    (
        String::from_utf8(output.stdout).expect("utf-8 stdout"),
        String::from_utf8(output.stderr).expect("utf-8 stderr"),
        output.status.code(),
    )
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("repl")
        .join(name);
    std::fs::create_dir_all(&dir).expect("create the scratch dir");
    dir
}

#[test]
fn piped_input_runs_quietly_and_echoes_values() {
    let (stdout, stderr, code) = repl("such x = 20\nbark x + 1\nsuch x = 100\nx * 2\n\"a\\\"b\"\n");
    assert_eq!(stdout, "21\n200\n\"a\\\"b\"\n");
    assert_eq!(stderr, "");
    assert_eq!(code, Some(0));
}

#[test]
fn piped_input_exits_non_zero_after_any_error_and_keeps_going() {
    let (stdout, _, code) = repl("bark nope\nbark 7\n");
    assert_eq!(stdout, "7\n");
    assert_eq!(code, Some(1));
}

#[test]
fn a_construct_pending_at_the_end_of_input_still_runs() {
    let (stdout, _, code) = repl("such f:\n    return 1\nwow\nbark f()\nbark 2\n");
    assert_eq!(stdout, "1\n2\n");
    assert_eq!(code, Some(0));
}

#[test]
fn a_blank_line_inside_a_function_does_not_cut_it_short() {
    let (stdout, stderr, _) = repl("such f:\n    such x = 1\n\n    return x\nwow\n\nbark f()\n");
    assert_eq!(stdout, "1\n", "{stderr}");
}

#[test]
fn wow_alone_ends_the_session() {
    let (stdout, _, code) = repl("bark 1\nwow\nbark 2\n");
    assert_eq!(stdout, "1\n");
    assert_eq!(code, Some(0));
}

#[test]
fn gib_reads_the_next_line_of_input() {
    let (stdout, stderr, code) = repl("such name = gib()\nkabosu\nbark \"hi \" + name\n");
    assert_eq!(stdout, "hi kabosu\n", "{stderr}");
    assert_eq!(code, Some(0));
}

#[test]
fn env_exit_ends_the_session_with_its_code() {
    let (stdout, stderr, code) = repl(
        "so env\nbark 1\nbark undefined_thing\npls\n    env.exit(3)\noh no e!\n    bark \"caught\"\n\nbark 2\n",
    );
    assert_eq!(stdout, "1\n");
    assert!(!stderr.contains("env.exit"), "{stderr}");
    assert_eq!(
        code,
        Some(3),
        "the code env.exit asked for, past an earlier error"
    );
    let (stdout, stderr, code) = repl("so env\nenv.exit()\nbark 2\n");
    assert_eq!((stdout.as_str(), stderr.as_str(), code), ("", "", Some(0)));
}

#[test]
fn a_runtime_error_shows_the_line_of_the_snippet_it_happened_in() {
    let (_, stderr, _) = repl("such f:\n    bark 1\n    return 1 // 0\nwow\n\nbark 2\nf()\n");
    assert_eq!(
        stderr,
        "very error. much broken. (DivisionByZero)\n\n  <repl-1>:3:12 in f\n  3 |     return 1 // 0\n    |            ^^^^^^ cannot // by zero\n\n  from <repl-3>:1:1\n  1 | f()\n    | ---\n"
    );
}

#[test]
fn repl_rejects_a_float_literal_past_the_float_range() {
    let (_, stderr, _) = repl(&format!("bark {}.0\nbark 7\n", "9".repeat(400)));
    assert!(
        stderr.starts_with("very float. much big. (error E0111)\n\n  <repl-1>:1:6\n"),
        "a Float literal past the Float range should be a diagnostic, got:\n{stderr}"
    );
}

#[test]
fn shadowing_a_parent_class_keeps_the_session_working() {
    let (stdout, stderr, code) = repl(
        "many Dog:\n    such speak:\n        return \"woof\"\n    wow\nwow\n\n\
         many Shibe much Dog:\n    such sit:\n        return 1\n    wow\nwow\n\n\
         such Dog = 5\nShibe().speak()\nbark Dog\n",
    );
    assert_eq!(stdout, "\"woof\"\n5\n", "{stderr}");
    assert_eq!(code, Some(0));
}

#[test]
fn repl_rejects_a_keyword_argument_on_a_method_before_running_it() {
    let (stdout, _, _) = repl("such xs = [1]\nxs.append(x = 2)\nbark len(xs)\n");
    assert_eq!(stdout, "1\n", "the rejected append must not run");
}

#[test]
fn pack_zoom_runs_in_the_repl() {
    let (stdout, stderr, _) = repl(
        "so pack\nsuch base = 10\nsuch add much n:\n    return n + base\nwow\n\n\
         pack.fetch(pack.zoom(add, [5]))\n",
    );
    assert_eq!(stdout, "15\n", "{stderr}");
}

const HELPER: &str = "so ITEMS = []\n\nsuch count:\n    return len(ITEMS)\nwow\n\nsuch boom much x:\n    return x // 0\nwow\nwow\n";

#[test]
fn a_user_module_imports_once_and_reloads_on_request() {
    let dir = scratch("modules");
    std::fs::write(dir.join("helper.doge"), HELPER).expect("write the module");
    let output = repl_in(
        &dir,
        "so helper\nhelper.ITEMS.append(1)\nso helper\nhelper.count()\n\
         so pack\npack.fetch(pack.zoom(helper.count, []))\n:reload\nhelper.count()\n\
         helper.count(1)\nhelper.boom(1)\n",
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stdout, "1\n1\n0\n", "{stderr}");
    assert!(
        stderr.contains("helper.count takes 0 arguments, got 1"),
        "a module call is checked like a build's, got:\n{stderr}"
    );
    assert!(
        stderr.ends_with(
            "  helper.doge:8:12 in boom\n  8 |     return x // 0\n    |            ^^^^^^ cannot // by zero\n\n  \
             from <repl-9>:1:1\n  1 | helper.boom(1)\n    | --------------\n"
        ),
        "an error in a module shows the module's line, then the entry's call, got:\n{stderr}"
    );
}

#[test]
fn a_module_that_fails_to_load_points_at_the_entry_importing_it() {
    let dir = scratch("failing_module");
    std::fs::write(dir.join("bad.doge"), "so X = 1 // 0\nwow\n").expect("write the module");
    let output = repl_in(&dir, "so bad\nbark 3\n");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stdout, "3\n", "the session goes on: {stderr}");
    assert!(
        stderr.ends_with(
            "  bad.doge:1:8\n  1 | so X = 1 // 0\n    |        ^^^^^^ cannot // by zero\n\n  \
             from <repl-1>:1:1\n  1 | so bad\n    | ------\n"
        ),
        "a module's failing initializer shows, then the import that ran it, got:\n{stderr}"
    );
}

#[test]
fn warnings_print_but_an_entrys_unused_import_does_not() {
    let dir = scratch("warnings");
    std::fs::write(dir.join("helper.doge"), HELPER).expect("write the module");
    let output = repl_in(
        &dir,
        "so helper\nso nerd\nsuch f:\n    return 1\n    bark 2\nwow\n\nf()\n",
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stdout, "1\n", "{stderr}");
    assert!(stderr.contains("very unreachable. much skip."), "{stderr}");
    assert!(!stderr.contains("very import. much unused."), "{stderr}");
    assert_eq!(output.status.code(), Some(0), "a warning fails nothing");
}

#[test]
fn load_runs_a_script_into_the_session() {
    let dir = scratch("load");
    std::fs::create_dir_all(dir.join("lib")).expect("create lib");
    std::fs::write(dir.join("lib").join("helper.doge"), HELPER).expect("write the module");
    std::fs::write(
        dir.join("lib").join("main.doge"),
        "so helper\nsuch total = helper.count() + 2\nbark \"loaded\"\nwow\n",
    )
    .expect("write the script");
    let output = repl_in(&dir, ":load lib/main.doge\ntotal\n:load\n:load nope.doge\n");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stdout, "loaded\n2\n", "{stderr}");
    assert!(stderr.contains(":load needs the script to run"), "{stderr}");
    assert!(stderr.contains("doge cannot find nope.doge"), "{stderr}");
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn commands_and_words_that_mean_leave_or_help() {
    let (stdout, stderr, _) =
        repl("exit\nhelp\nsuch quit = 3\nquit\n:help\n:reset\nquit\n:what\n:quit\nbark 9\n");
    assert!(stdout.starts_with(
        "such leave: type :quit or wow, or press ctrl-d\nsuch help: type :help\n3\nsuch commands:\n"
    ));
    assert!(
        stdout.ends_with("such leave: type :quit or wow, or press ctrl-d\n"),
        ":reset forgets quit, and :quit leaves before bark 9, got:\n{stdout}"
    );
    assert!(stderr.contains("the repl has no command :what"), "{stderr}");
}

#[test]
fn piped_reports_stand_apart_and_colour_their_headlines() {
    let (_, stderr, _) = repl(":what\nbark nope\n:huh\n");
    let command = "very command. much confuse.\n\n  the repl has no command";
    let fix = "such fix: type :help to see the commands\n";
    assert!(
        stderr.starts_with(&format!("{command} :what\n\n{fix}\n")),
        "{stderr}"
    );
    assert!(
        stderr.ends_with(&format!("\n\n{command} :huh\n\n{fix}")),
        "{stderr}"
    );
    let output = doge()
        .args(["--color", "always", "repl"])
        .env("DOGE_HISTORY", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            child
                .stdin
                .take()
                .expect("piped stdin")
                .write_all(b":what\n")?;
            child.wait_with_output()
        })
        .expect("the repl should run");
    let coloured = String::from_utf8_lossy(&output.stderr);
    assert!(
        coloured.starts_with("\x1b[1;31mvery command. much confuse.\x1b[0m"),
        "{coloured}"
    );
    assert!(
        coloured.contains("\x1b[1;32msuch fix:\x1b[0m"),
        "{coloured}"
    );
}

/// `doge repl` on a terminal (util-linux `script` provides one), keeping its
/// history in `history` (empty keeps none), with `send` typing text and then
/// waiting that many milliseconds. `None` when `script` is missing off CI; on
/// CI (`CI` set) a missing `script` fails.
#[cfg(target_os = "linux")]
fn terminal_repl(history: &Path) -> Option<(std::process::Child, impl FnMut(&str, u64))> {
    let command = format!("{} repl", env!("CARGO_BIN_EXE_doge"));
    let started = std::process::Command::new("script")
        .args(["-qec", &command, "/dev/null"])
        .env("DOGE_HISTORY", history)
        .env("TERM", "dumb")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match started {
        Ok(child) => child,
        Err(err)
            if err.kind() == std::io::ErrorKind::NotFound && std::env::var_os("CI").is_none() =>
        {
            eprintln!("skipped: script(1) from util-linux is not installed");
            return None;
        }
        Err(err) => panic!("cannot start script(1) from util-linux, which CI must have: {err}"),
    };
    let mut stdin = child.stdin.take().expect("piped stdin");
    let send = move |text: &str, wait: u64| {
        match stdin
            .write_all(text.as_bytes())
            .and_then(|()| stdin.flush())
        {
            Err(err) if err.kind() != std::io::ErrorKind::BrokenPipe => {
                panic!("write to the terminal: {err}")
            }
            _ => {}
        }
        std::thread::sleep(std::time::Duration::from_millis(wait));
    };
    Some((child, send))
}

/// On a terminal, Ctrl-C stops a running snippet, even one waiting in
/// `nap.rest`, without ending the session, and `pls` cannot catch it.
#[cfg(target_os = "linux")]
#[test]
fn ctrl_c_stops_a_snippet_and_the_session_goes_on() {
    let Some((child, mut send)) = terminal_repl(Path::new("")) else {
        return;
    };
    send("", 500);
    send(
        "pls\r    while true:\r        such x = 1\roh no e!\r    bark \"caught\"\r\r",
        1000,
    );
    send("\u{3}", 500);
    send("bark 42\r", 500);
    send("so nap\rnap.rest(30)\r", 1000);
    send("\u{3}", 500);
    send("bark 43\r", 500);
    send("\u{4}", 500);
    drop(send);
    let output = child.wait_with_output().expect("script should finish");
    let shown = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        shown.matches("very interrupt. much stop.").count(),
        2,
        "{shown}"
    );
    assert!(
        !shown.contains("caught\r\n"),
        "pls must not catch ctrl-c:\n{shown}"
    );
    assert!(shown.contains("42"), "the session goes on:\n{shown}");
    assert!(shown.contains("43"), "the rest stopped:\n{shown}");
}

/// On a terminal, `env.exit` ends the session with its code, and the history
/// still keeps every entry, the one that exited too.
#[cfg(target_os = "linux")]
#[test]
fn env_exit_on_a_terminal_keeps_the_history() {
    let history = scratch("exit_history").join("history");
    let _ = std::fs::remove_file(&history);
    let Some((child, mut send)) = terminal_repl(&history) else {
        return;
    };
    send("", 500);
    send("bark 7\r", 300);
    send("so env\r", 300);
    send("env.exit(4)\r", 800);
    send("bark 4 + 4\r", 300);
    drop(send);
    let output = child.wait_with_output().expect("script should finish");
    let shown = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(4), "{shown}");
    assert!(
        !shown.contains("\n8\r\n"),
        "nothing runs after the exit:\n{shown}"
    );
    let kept = std::fs::read_to_string(&history).expect("the history is saved");
    assert!(kept.ends_with("bark 7\nso env\nenv.exit(4)\n"), "{kept}");
}

/// On a terminal, Ctrl-C stops a pup's `gib` at once. The line that read was
/// waiting for is the next entry, read without line editing, so the editor
/// never competes with that read for the terminal.
#[cfg(target_os = "linux")]
#[test]
fn ctrl_c_stops_a_pups_gib_and_the_next_line_is_an_entry() {
    let Some((child, mut send)) = terminal_repl(Path::new("")) else {
        return;
    };
    send("", 500);
    send("so pack\rsuch read:\r    return gib()\rwow\r\r", 300);
    send("pack.fetch(pack.zoom(read, []))\r", 700);
    send("\u{3}", 500);
    send("bark 6 * 7\r", 500);
    send("pack.fetch(pack.zoom(read, []))\r", 500);
    send("kabosu\r", 500);
    send("\u{4}", 500);
    drop(send);
    let output = child.wait_with_output().expect("script should finish");
    let shown = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        shown.matches("very interrupt. much stop.").count(),
        1,
        "{shown}"
    );
    assert!(shown.contains("\n42\r\n"), "the next line ran:\n{shown}");
    assert!(
        shown.contains("\"kabosu\""),
        "a later gib reads its own line:\n{shown}"
    );
}

#[test]
fn the_echo_shows_an_object_through_its_hook_and_constants_persist() {
    let input = "many P:\n    so K = 5\n    such show:\n        return \"pee\"\n    wow\nwow\n\nP()\n[P(), \"s\"]\nP.K\nmany Bad:\n    such show:\n        return 1\n    wow\nwow\n\nBad()\n";
    let (stdout, stderr, code) = repl(input);
    assert_eq!(stdout, "pee\n[pee, \"s\"]\n5\n");
    assert!(
        stderr.contains("Bad.show must return a Str, got an Int"),
        "{stderr}"
    );
    assert_eq!(code, Some(1));
}

#[test]
fn a_line_right_after_a_definition_is_an_entry_of_its_own() {
    let (stdout, stderr, code) =
        repl("many Q:\n    so K = 2\nwow\nQ.K\nsuch f:\n    return 3\nwow\nf()\n");
    assert_eq!(stdout, "2\n3\n");
    assert_eq!(stderr, "");
    assert_eq!(code, Some(0));
}

#[test]
fn a_redefined_class_leaves_the_old_ones_constants_to_its_instances_and_pups() {
    let input = "so pack\nmany A:\n    so K = \"old\"\n    such who:\n        return self.K\n    wow\nwow\n\
                 such a = A()\nmany A:\n    so K = \"new\"\nwow\na.K\na.who()\nA.K\n\
                 such ask much x:\n    return x.who()\nwow\npack.fetch(pack.zoom(ask, [a]))\n";
    let (stdout, stderr, code) = repl(input);
    assert_eq!(stdout, "\"old\"\n\"old\"\n\"new\"\n\"old\"\n", "{stderr}");
    assert_eq!(code, Some(0));
}

#[test]
fn a_loop_variable_stays_inside_its_loop_entries_later() {
    let (stdout, stderr, code) = repl("for i in range(2):\n    bark i\n\n1\ni\n");
    assert_eq!(stdout, "0\n1\n1\n");
    assert!(stderr.contains("doge does not know the name i"), "{stderr}");
    assert_eq!(code, Some(1));
}

#[test]
fn a_constant_declared_in_a_block_cannot_be_reassigned_and_a_redeclared_one_can() {
    let (stdout, stderr, _) =
        repl("if true:\n    so Z = 1\n\nZ = 2\nZ\nso K = 1\nsuch K = 3\nK = 9\nK\n");
    assert_eq!(stdout, "1\n9\n", "{stderr}");
    assert!(stderr.contains("cannot reassign so Z"), "{stderr}");
    assert!(!stderr.contains("so K"), "{stderr}");
}

#[test]
fn exit_called_like_a_function_says_how_to_leave_and_a_command_typo_gets_a_suggestion() {
    let (stdout, stderr, _) = repl("exit()\nquit()\nhelp()\n:q\n:relaod\n:zzz\n");
    assert_eq!(
        stdout,
        "such leave: type :quit or wow, or press ctrl-d\n\
         such leave: type :quit or wow, or press ctrl-d\nsuch help: type :help\n"
    );
    assert!(stderr.contains("did you mean :quit?"), "{stderr}");
    assert!(stderr.contains("did you mean :reload?"), "{stderr}");
    assert!(
        stderr.contains("the repl has no command :zzz\n\nsuch fix: type :help"),
        "{stderr}"
    );
}

#[test]
fn a_class_whose_constants_never_ran_is_gone_after_the_failed_entry() {
    let dir = scratch("unran_class");
    std::fs::write(
        dir.join("broken.doge"),
        "bark 1 / 0\nmany K:\n    so A = 5\nwow\nwow\n",
    )
    .expect("write the script");
    let output = repl_in(
        &dir,
        ":load broken.doge\nK.A\nmany K:\n    so A = 6\nwow\nK.A\n",
    );
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert_eq!(stdout, "6\n", "{stderr}");
    assert!(stderr.contains("doge does not know the name K"), "{stderr}");
}

#[test]
fn lines_after_a_finished_block_are_entries_of_their_own() {
    let (stdout, stderr, code) =
        repl("for i in range(2):\n    bark i\n1 + 1\n\"x\"\nif true:\n    bark 1 / 0\nbark \"after\"\n[1,\n 2]\n\"s\"\n");
    assert_eq!(stdout, "0\n1\n2\n\"x\"\nafter\n[1, 2]\n\"s\"\n");
    assert!(stderr.contains("DivisionByZero"), "{stderr}");
    assert_eq!(code, Some(1));
}

#[test]
fn a_zoom_that_cannot_copy_a_class_constant_names_it_as_written() {
    let input = "so pack\nsuch idle:\n    return 1\nwow\nmany H:\n    so P = pack.zoom(idle, [])\n    such get:\n        return self.P\n    wow\nwow\n\
                 such ask much h:\n    return h.get()\nwow\npls\n    pack.fetch(pack.zoom(ask, [H()]))\noh no e!\n    bark e.message\n\n";
    let (stdout, stderr, _) = repl(input);
    assert_eq!(
        stdout,
        "pack.zoom cannot copy the global H.P into the pup: cannot send a Pup to another pup\n",
        "{stderr}"
    );
}

#[test]
fn input_that_is_not_utf8_is_reported_in_plain_words() {
    let output = repl_in(Path::new(env!("CARGO_TARGET_TMPDIR")), b"bark 1\n\xff\n");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "very input. much unreadable.\n\n  doge could not read the repl's input: the data is not \
         valid UTF-8 text\n\nsuch fix: send the repl UTF-8 text\n"
    );
    assert_eq!(output.status.code(), Some(1));
}
