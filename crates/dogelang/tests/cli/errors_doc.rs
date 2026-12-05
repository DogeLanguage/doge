//! The reports quoted in docs/ERRORS.md are real output: each is regenerated here from
//! `fixtures/errors_doc` and must appear in the doc verbatim.

use crate::common::{cli_fixtures_dir, doge_cached};

const ERRORS_MD: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/ERRORS.md");

/// `doge <command> <script>` run from the fixture folder by the interpreter, so the report
/// names the script by its bare file name; its stderr.
fn report(command: &str, script: &str) -> String {
    let output = doge_cached()
        .current_dir(cli_fixtures_dir().join("errors_doc"))
        .env("DOGE_INTERP", "1")
        .args([command, script])
        .output()
        .expect("the doge binary should run");
    assert_eq!(output.status.code(), Some(1), "{script} should fail");
    String::from_utf8(output.stderr).expect("utf-8 stderr")
}

#[test]
fn every_quoted_report_is_current() {
    let doc = std::fs::read_to_string(ERRORS_MD)
        .expect("read docs/ERRORS.md")
        .replace('\r', "");
    let stale: Vec<String> = [
        ("check", "hello.doge"),
        ("check", "check.doge"),
        ("bark", "feed.doge"),
        ("bark", "countdown.doge"),
    ]
    .into_iter()
    .filter_map(|(command, script)| {
        let shown = report(command, script);
        let quoted = format!("```\n{}```\n", shown);
        (!doc.contains(&quoted)).then(|| format!("doge {command} {script}:\n{shown}"))
    })
    .collect();
    assert!(
        stale.is_empty(),
        "docs/ERRORS.md must quote these reports verbatim, each as a whole ``` block; paste \
         the current output:\n\n{}",
        stale.join("\n")
    );
}
